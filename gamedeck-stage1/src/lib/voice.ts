/**
 * One voice call with a friend. The sound goes straight between the two PCs
 * (WebRTC); `send` only carries the few notes that set it up.
 */

export interface Note {
  kind: "ring" | "accept" | "decline" | "busy" | "hangup" | "offer" | "answer" | "ice" | "muted";
  /** One call. */
  call: string;
  /** Which of the sender's PCs this is, and which of the receiver's it is for. */
  device: string;
  to?: string;
  sdp?: string;
  candidates?: RTCIceCandidateInit[];
  muted?: boolean;
  /** With "hangup": it was the network, not a person. */
  trouble?: boolean;
}

export type Call =
  | { phase: "idle" }
  | {
      /** calling: theirs rings. ringing: this one rings. */
      phase: "calling" | "ringing" | "connecting" | "talking";
      friend: string;
      muted: boolean;
      theyMuted: boolean;
      /** When the talking began, in milliseconds. */
      since: number | null;
      speaking: boolean;
      theySpeak: boolean;
    };

export interface VoiceOptions {
  send: (friend: string, note: Note) => Promise<void>;
  onChange: (call: Call) => void;
  /** A call ended or never came about, in words for the person. */
  onEnd: (friend: string, reason: End) => void;
  /** The microphone chosen in the settings, or "" for Windows' own choice. */
  microphone: () => string;
}

export type End =
  | "over"
  | "no-answer"
  | "missed"
  | "declined"
  | "busy"
  | "no-microphone"
  | "microphone-blocked"
  | "no-connection"
  | "lost"
  | "not-sent";

// How each PC finds out its own address on the internet. No sound passes here.
const SERVERS: RTCIceServer[] = [
  { urls: ["stun:stun.cloudflare.com:3478", "stun:stun.l.google.com:19302"] },
];
const RING_EVERY = 2500;
const RING_FOR = 35_000;
/** Without a new ring for this long, they gave up. */
const STILL_RINGING = 9000;
const CONNECT_WITHIN = 25_000;
/** A hiccup in the network may heal by itself. */
const MAY_HEAL = 12_000;
const LOUD = 0.012;

export function microphoneSettings(id: string): MediaStreamConstraints {
  return {
    audio: {
      echoCancellation: true,
      noiseSuppression: true,
      autoGainControl: true,
      // "ideal": an unplugged microphone must not make calls impossible.
      ...(id ? { deviceId: { ideal: id } } : {}),
    },
  };
}

/** How loud it is right now, from 0 to about 1. */
export class Meter {
  private readonly context = new AudioContext();
  private readonly analyser = this.context.createAnalyser();
  private readonly samples = new Float32Array(1024);

  constructor(stream: MediaStream) {
    this.analyser.fftSize = 1024;
    this.context.createMediaStreamSource(stream).connect(this.analyser);
    void this.context.resume();
  }

  level(): number {
    this.analyser.getFloatTimeDomainData(this.samples);
    let sum = 0;
    for (const sample of this.samples) sum += sample * sample;
    return Math.sqrt(sum / this.samples.length);
  }

  close(): void {
    void this.context.close();
  }
}

const newId = () => crypto.randomUUID();

interface Live {
  id: string;
  friend: string;
  /** Who began. They make the offers, so the two never cross. */
  mine: boolean;
  /** The friend's PC that is in this call. */
  device: string | null;
  microphone: MediaStream | null;
  peer: RTCPeerConnection | null;
  /** Arrived before there was anything to add them to. */
  early: RTCIceCandidateInit[];
  outgoing: RTCIceCandidateInit[];
  timers: Set<number>;
  quiet: number | null;
  meters: { me: Meter | null; them: Meter | null };
  retried: boolean;
}

export class Voice {
  readonly device = newId();
  private call: Call = { phase: "idle" };
  private live: Live | null = null;
  /** Calls that are over: a late ring must not bring one back. */
  private readonly past = new Set<string>();
  private readonly speaker = new Audio();

  constructor(private readonly options: VoiceOptions) {
    this.speaker.autoplay = true;
  }

  get current(): Call {
    return this.call;
  }

  // ------------------------------------------------------- what people do

  async start(friend: string): Promise<void> {
    if (this.live) return;
    const live = this.begin(newId(), friend, true, "calling");
    if (!(await this.openMicrophone(live))) return;
    const ring = () => {
      this.send(live, { kind: "ring" }).catch(() => this.end(live, "not-sent"));
    };
    ring();
    this.every(live, RING_EVERY, ring);
    this.after(live, RING_FOR, () => this.call.phase === "calling" && this.hangUp("no-answer"));
  }

  async accept(): Promise<void> {
    const { live } = this;
    if (!live || this.call.phase !== "ringing") return;
    this.update({ phase: "connecting" });
    this.stopTimers(live);
    if (!(await this.openMicrophone(live))) return;
    this.mustConnect(live);
    await this.send(live, { kind: "accept" }).catch(() => this.end(live, "not-sent"));
  }

  decline(): void {
    const { live } = this;
    if (!live || this.call.phase !== "ringing") return;
    void this.send(live, { kind: "decline" }).catch(() => undefined);
    this.end(live, "over");
  }

  hangUp(reason: End = "over"): void {
    const { live } = this;
    if (!live) return;
    const trouble = reason === "no-connection" || reason === "lost";
    void this.send(live, { kind: "hangup", trouble }).catch(() => undefined);
    this.end(live, reason);
  }

  setMuted(muted: boolean): void {
    const { live } = this;
    if (!live) return;
    live.microphone?.getAudioTracks().forEach((track) => (track.enabled = !muted));
    this.update({ muted, speaking: false });
    if (live.device) void this.send(live, { kind: "muted", muted }).catch(() => undefined);
  }

  setVolume(volume: number): void {
    this.speaker.volume = Math.min(1, Math.max(0, volume));
  }

  /** Moves a running call to the microphone that is chosen now. */
  async changeMicrophone(): Promise<void> {
    const { live } = this;
    if (!live?.microphone) return;
    const old = live.microphone;
    if (!(await this.openMicrophone(live))) return;
    const [track] = live.microphone.getAudioTracks();
    await live.peer?.getSenders()[0]?.replaceTrack(track);
    old.getTracks().forEach((one) => one.stop());
  }

  // --------------------------------------------------------- what arrives

  /** `mine`: this same person did it, on another PC. */
  async receive(friend: string, note: Note, mine: boolean): Promise<void> {
    if (!note || typeof note.call !== "string" || typeof note.device !== "string") return;
    const live = this.live?.id === note.call && this.live.friend === friend ? this.live : null;
    if (mine) {
      // Answered over there, so it can stop ringing here.
      const settled = note.kind === "accept" || note.kind === "decline";
      if (live && settled && this.call.phase === "ringing") this.end(live, "over");
      return;
    }
    if (note.to && note.to !== this.device) return;
    if (note.kind === "ring") return this.rung(friend, note, live);
    if (!live) return;
    // Once it is settled who talks, their other PCs have no say.
    if (live.device && note.device !== live.device) return;

    switch (note.kind) {
      case "accept":
        if (this.call.phase !== "calling") return;
        live.device = note.device;
        this.stopTimers(live);
        this.update({ phase: "connecting" });
        this.mustConnect(live);
        await this.offer(live);
        return;
      case "decline":
        return this.end(live, "declined");
      case "busy":
        return this.end(live, "busy");
      case "hangup":
        if (this.call.phase === "ringing") return this.end(live, "missed");
        // Whoever noticed first hangs up for both, and both should know why.
        if (note.trouble === true) return this.end(live, this.talked() ? "lost" : "no-connection");
        return this.end(live, "over");
      case "muted":
        return this.update({ theyMuted: note.muted === true, theySpeak: false });
      case "offer": {
        if (live.mine || !note.sdp || this.call.phase === "ringing") return;
        live.device = note.device;
        const peer = live.peer ?? this.connect(live);
        await peer.setRemoteDescription({ type: "offer", sdp: note.sdp });
        await peer.setLocalDescription(await peer.createAnswer());
        await this.send(live, { kind: "answer", sdp: peer.localDescription?.sdp });
        return this.addEarly(live);
      }
      case "answer":
        if (!live.mine || !note.sdp || live.peer?.signalingState !== "have-local-offer") return;
        await live.peer.setRemoteDescription({ type: "answer", sdp: note.sdp });
        return this.addEarly(live);
      case "ice":
        live.early.push(...(Array.isArray(note.candidates) ? note.candidates : []));
        return this.addEarly(live);
    }
  }

  private rung(friend: string, note: Note, known: Live | null): void {
    if (known) {
      if (this.call.phase === "ringing") this.waitForRing(known);
      return;
    }
    if (this.past.has(note.call)) return;
    const { live } = this;
    if (live) {
      // Both called each other in the same moment. The lower id wins on both
      // sides, and the one who wanted to talk anyway picks up by themselves.
      if (this.call.phase === "calling" && live.friend === friend) {
        if (live.id < note.call) return;
        this.past.add(live.id);
        this.close(live);
        const theirs = this.begin(note.call, friend, false, "ringing");
        theirs.device = note.device;
        void this.accept();
        return;
      }
      void this.options
        .send(friend, { kind: "busy", call: note.call, device: this.device, to: note.device })
        .catch(() => undefined);
      return;
    }
    const ringing = this.begin(note.call, friend, false, "ringing");
    ringing.device = note.device;
    this.waitForRing(ringing);
  }

  private waitForRing(live: Live): void {
    if (live.quiet !== null) window.clearTimeout(live.quiet);
    live.quiet = this.after(live, STILL_RINGING, () => {
      if (this.call.phase === "ringing") this.end(live, "missed");
    });
  }

  // ------------------------------------------------------- the connection

  private connect(live: Live): RTCPeerConnection {
    const peer = new RTCPeerConnection({ iceServers: SERVERS, bundlePolicy: "max-bundle" });
    live.peer = peer;
    live.microphone?.getTracks().forEach((track) => peer.addTrack(track, live.microphone!));
    peer.ontrack = (event) => {
      const stream = event.streams[0] ?? new MediaStream([event.track]);
      this.speaker.srcObject = stream;
      void this.speaker.play().catch(() => undefined);
      live.meters.them?.close();
      live.meters.them = new Meter(stream);
    };
    peer.onicecandidate = ({ candidate }) => {
      if (!candidate) return;
      live.outgoing.push(candidate.toJSON());
      // They come in bursts; the server only likes so many notes a second.
      if (live.outgoing.length === 1) {
        // Not one of the call's own timers: those end once it connects, and a
        // better way may still be found after that.
        window.setTimeout(() => {
          const candidates = live.outgoing.splice(0);
          if (this.live !== live) return;
          void this.send(live, { kind: "ice", candidates }).catch(() => undefined);
        }, 150);
      }
    };
    peer.onconnectionstatechange = () => this.moved(live, peer);
    return peer;
  }

  private moved(live: Live, peer: RTCPeerConnection): void {
    if (this.live !== live) return;
    if (peer.connectionState === "connected") {
      this.stopTimers(live);
      live.retried = false;
      const since = this.call.phase === "idle" ? null : this.call.since;
      this.update({ phase: "talking", since: since ?? Date.now() });
      if (this.call.phase !== "idle" && this.call.muted) this.setMuted(true);
      this.every(live, 120, () => this.listen(live));
    } else if (peer.connectionState === "disconnected" || peer.connectionState === "failed") {
      if (this.call.phase === "talking") {
        this.stopTimers(live);
        this.update({ phase: "connecting", speaking: false, theySpeak: false });
        this.after(live, MAY_HEAL, () => this.hangUp("lost"));
      }
      if (peer.connectionState === "failed") {
        if (live.mine && !live.retried) {
          live.retried = true;
          void this.offer(live, true);
        } else if (live.retried) {
          this.hangUp(this.talked() ? "lost" : "no-connection");
        }
      }
    }
  }

  private async offer(live: Live, again = false): Promise<void> {
    const peer = live.peer ?? this.connect(live);
    await peer.setLocalDescription(await peer.createOffer({ iceRestart: again }));
    await this.send(live, { kind: "offer", sdp: peer.localDescription?.sdp }).catch(() =>
      this.end(live, "not-sent"),
    );
  }

  private async addEarly(live: Live): Promise<void> {
    if (!live.peer?.remoteDescription) return;
    for (const candidate of live.early.splice(0)) {
      // One address that can't be used is not the end: there are more.
      await live.peer.addIceCandidate(candidate).catch(() => undefined);
    }
  }

  private mustConnect(live: Live): void {
    this.after(live, CONNECT_WITHIN, () => {
      if (this.call.phase === "connecting") this.hangUp("no-connection");
    });
  }

  private listen(live: Live): void {
    if (this.call.phase !== "talking") return;
    const speaking = !this.call.muted && (live.meters.me?.level() ?? 0) > LOUD;
    const theySpeak = !this.call.theyMuted && (live.meters.them?.level() ?? 0) > LOUD;
    if (speaking !== this.call.speaking || theySpeak !== this.call.theySpeak) {
      this.update({ speaking, theySpeak });
    }
  }

  private async openMicrophone(live: Live): Promise<boolean> {
    let stream: MediaStream;
    try {
      stream = await navigator.mediaDevices.getUserMedia(
        microphoneSettings(this.options.microphone()),
      );
    } catch (err) {
      const blocked = err instanceof DOMException && err.name === "NotAllowedError";
      if (this.live === live && !live.microphone) {
        void this.send(live, { kind: live.mine ? "hangup" : "decline" }).catch(() => undefined);
        this.end(live, blocked ? "microphone-blocked" : "no-microphone");
      }
      return false;
    }
    // They hung up while Windows was asking about the microphone.
    if (this.live !== live) {
      stream.getTracks().forEach((track) => track.stop());
      return false;
    }
    live.microphone = stream;
    if (this.call.phase !== "idle" && this.call.muted) {
      stream.getAudioTracks().forEach((track) => (track.enabled = false));
    }
    live.meters.me?.close();
    live.meters.me = new Meter(stream);
    return true;
  }

  // -------------------------------------------------------- bookkeeping

  private talked(): boolean {
    return this.call.phase !== "idle" && this.call.since !== null;
  }

  private begin(id: string, friend: string, mine: boolean, phase: "calling" | "ringing"): Live {
    this.live = {
      id,
      friend,
      mine,
      device: null,
      microphone: null,
      peer: null,
      early: [],
      outgoing: [],
      timers: new Set(),
      quiet: null,
      meters: { me: null, them: null },
      retried: false,
    };
    this.call = {
      phase,
      friend,
      muted: false,
      theyMuted: false,
      since: null,
      speaking: false,
      theySpeak: false,
    };
    this.options.onChange(this.call);
    return this.live;
  }

  private end(live: Live, reason: End): void {
    if (this.live !== live) return;
    this.past.add(live.id);
    this.close(live);
    this.live = null;
    this.call = { phase: "idle" };
    this.options.onChange(this.call);
    this.options.onEnd(live.friend, reason);
  }

  private close(live: Live): void {
    this.stopTimers(live);
    if (live.peer) {
      live.peer.onconnectionstatechange = null;
      live.peer.close();
    }
    live.microphone?.getTracks().forEach((track) => track.stop());
    live.meters.me?.close();
    live.meters.them?.close();
    this.speaker.srcObject = null;
  }

  private update(change: Partial<Exclude<Call, { phase: "idle" }>>): void {
    if (this.call.phase === "idle") return;
    this.call = { ...this.call, ...change };
    this.options.onChange(this.call);
  }

  private send(live: Live, note: Omit<Note, "call" | "device" | "to">): Promise<void> {
    return this.options.send(live.friend, {
      ...note,
      call: live.id,
      device: this.device,
      // A ring is for every PC they have.
      ...(live.device && note.kind !== "ring" ? { to: live.device } : {}),
    });
  }

  private after(live: Live, wait: number, what: () => void): number {
    const timer = window.setTimeout(() => {
      live.timers.delete(timer);
      if (this.live === live) what();
    }, wait);
    live.timers.add(timer);
    return timer;
  }

  private every(live: Live, wait: number, what: () => void): void {
    live.timers.add(window.setInterval(() => this.live === live && what(), wait));
  }

  private stopTimers(live: Live): void {
    for (const timer of live.timers) window.clearTimeout(timer);
    live.timers.clear();
  }
}
