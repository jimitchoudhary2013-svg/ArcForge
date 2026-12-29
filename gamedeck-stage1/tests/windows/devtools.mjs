// The least it takes to press buttons in the app's own window from outside: it
// talks to the browser engine inside the app, which listens on a port only
// because the test asked for it.
import { writeFileSync } from "node:fs";

export const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

/** Repeats until the answer is truthy, and says what it was waiting for if not. */
export async function until(what, ask, seconds = 30) {
  const end = Date.now() + seconds * 1000;
  let last;
  while (Date.now() < end) {
    try {
      last = await ask();
      if (last) return last;
    } catch (err) {
      last = err;
    }
    await sleep(300);
  }
  const seen = last instanceof Error ? `${last.message} ${last.cause?.code ?? ""}` : JSON.stringify(last);
  throw new Error(`waited ${seconds} s for ${what}; last answer: ${seen}`);
}

/** Finds what a person would point at: something visible with this name. */
const FIND = `(name, kind) => {
  const label = [...document.querySelectorAll("label[for]")].find((l) => l.innerText.trim() === name);
  if (label && kind !== "button") return document.getElementById(label.htmlFor);
  const top = [...document.querySelectorAll('[role="dialog"]')].pop() ?? document;
  const all = [...top.querySelectorAll("button, summary, a, input, select, label")];
  const found = all.filter((el) => {
    const said = (el.getAttribute("aria-label") ?? el.innerText ?? "").trim();
    return said === name || said.split("\\n")[0] === name;
  });
  const el = found.find((el) => el.offsetParent !== null) ?? found[0];
  return el?.tagName === "LABEL" ? el.querySelector("input, select, textarea") : el;
}`;

export class Window {
  static async open(port) {
    const target = await until("the app's window", async () => {
      const targets = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
      return targets.find((t) => t.type === "page" && t.url.includes("tauri.localhost"));
    }, 60);
    const socket = new WebSocket(target.webSocketDebuggerUrl);
    await new Promise((ok, no) => {
      socket.onopen = ok;
      socket.onerror = () => no(new Error("the window did not answer"));
    });
    const window = new Window(socket);
    await window.send("Runtime.enable");
    await window.send("Page.enable");
    await until("the first page", () =>
      window.run('Boolean(window.__TAURI_INTERNALS__) && /GameDeck|ARCFORGE|Galideck/.test(document.body.innerText)'),
    );
    return window;
  }

  #socket;
  #next = 1;
  #waiting = new Map();
  /** Whatever the page complained about. */
  errors = [];

  constructor(socket) {
    this.#socket = socket;
    socket.onmessage = ({ data }) => {
      const message = JSON.parse(data);
      if (message.id) {
        const { ok, no } = this.#waiting.get(message.id);
        this.#waiting.delete(message.id);
        message.error ? no(new Error(message.error.message)) : ok(message.result);
      } else if (message.method === "Runtime.exceptionThrown") {
        const { exceptionDetails: e } = message.params;
        this.errors.push(e.exception?.description ?? e.text);
      } else if (message.method === "Runtime.consoleAPICalled" && message.params.type === "error") {
        this.errors.push(message.params.args.map((a) => a.value ?? a.description).join(" "));
      }
    };
  }

  close() {
    this.#socket.close();
  }

  send(method, params = {}) {
    const id = this.#next++;
    this.#socket.send(JSON.stringify({ id, method, params }));
    return new Promise((ok, no) => this.#waiting.set(id, { ok, no }));
  }

  async run(expression) {
    const { result, exceptionDetails: e } = await this.send("Runtime.evaluate", {
      expression,
      awaitPromise: true,
      returnByValue: true,
    });
    if (e) throw new Error(e.exception?.description ?? JSON.stringify(e.exception?.value) ?? e.text);
    return result.value;
  }

  /** Calls one of the app's own commands, for what needs a file window otherwise. */
  command(name, args = {}) {
    return this.run(
      `window.__TAURI_INTERNALS__.invoke(${JSON.stringify(name)}, ${JSON.stringify(args)})
        .catch((err) => Promise.reject(new Error(err.message ?? err)))`,
    );
  }

  text() {
    return this.run("document.body.innerText");
  }

  says(what, seconds = 30) {
    return until(`"${what}"`, async () => (await this.text()).includes(what), seconds);
  }

  has(name) {
    return this.run(`Boolean((${FIND})(${JSON.stringify(name)}))`);
  }

  /** Moves the real pointer there and presses the button. */
  async press(name, kind) {
    const at = await until(`"${name}" to press`, () =>
      this.run(`(() => {
        const el = (${FIND})(${JSON.stringify(name)}, ${JSON.stringify(kind ?? "")});
        if (!el || el.disabled || el.getAttribute("aria-disabled") === "true") return null;
        el.scrollIntoView({ block: "center" });
        const box = el.getBoundingClientRect();
        return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
      })()`),
    );
    await sleep(60);
    for (const type of ["mouseMoved", "mousePressed", "mouseReleased"]) {
      await this.send("Input.dispatchMouseEvent", { type, ...at, button: "left", clickCount: 1 });
    }
    await sleep(250);
  }

  async type(name, text) {
    await this.press(name);
    await this.run("document.activeElement.select?.()");
    await this.send("Input.insertText", { text });
  }

  async picture(file) {
    await sleep(500);
    const { data } = await this.send("Page.captureScreenshot", { format: "png" });
    writeFileSync(file, Buffer.from(data, "base64"));
  }
}
