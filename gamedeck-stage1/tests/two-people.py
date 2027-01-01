"""Two Radium windows, two people, one real call.

The pages are the app's own, in two separate browsers with made-up microphones
that beep. Only the server between them is a stand-in. The sound really goes
from one to the other, and is measured where it arrives.

    npx vite --port 1420 &   then   python3 tests/two-people.py [folder for pictures]
"""
import asyncio, sys
from playwright.async_api import async_playwright

PICTURES = sys.argv[1] if len(sys.argv) > 1 else None
ADA = dict(id="aaaaaaaa-0000-4000-8000-000000000001", username="ada", displayName="Ada", picture=None)
BEN = dict(id="bbbbbbbb-0000-4000-8000-000000000002", username="ben_10", displayName="Ben", picture=None)
CY = dict(id="cccccccc-0000-4000-8000-000000000003", username="cy", displayName="Cy", picture=None)
people = {p["id"]: p for p in (ADA, BEN, CY)}
pairs = {}          # frozenset of ids -> id of who asked, or True once friends
pages = {}          # person id -> list of pages
dropping = set()    # kinds of notes that get lost
passed = []
failures = 0

def check(what, ok, seen=""):
    global failures
    print(f"  {'ok  ' if ok else 'FAIL'} {what}" + ("" if ok else f"\n       saw: {seen}"))
    failures += not ok

TAURI = """
(() => {
  const handlers = new Map(); let next = 1; const listeners = [];
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: 'main' }, currentWebview: { windowLabel: 'main', label: 'main' } },
    transformCallback: (f) => { handlers.set(next, f); return next++; },
    unregisterCallback: (id) => handlers.delete(id),
    convertFileSrc: (p) => p,
    invoke: async (cmd, args) => {
      if (cmd === 'plugin:event|listen') { listeners.push([args.event, args.handler]); return args.handler; }
      if (cmd.startsWith('plugin:')) return cmd.includes('version') ? '1.0.0' : null;
      const answer = await window.server(cmd, JSON.stringify(args ?? {}));
      if (answer.error) throw { kind: 'user', message: answer.error };
      return answer.ok;
    },
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} };
  window.hear = (event, payload) => listeners.filter(([e]) => e === event).forEach(([, h]) => handlers.get(h)?.({ event, payload, id: 0 }));
  localStorage.setItem('arcforge.account-asked', 'yes');
  // Keeps hold of what arrives, to measure it.
  const Real = window.RTCPeerConnection;
  window.peers = [];
  window.RTCPeerConnection = function (c) { const p = new Real(window.broken ? { iceTransportPolicy: 'relay' } : c); window.peers.push(p); return p; };
})();
"""

def view(me):
    friends, asked_me, asked_them = [], [], []
    for pair, state in pairs.items():
        if me not in pair: continue
        (other,) = pair - {me}
        person = people[other]
        if state is True: friends.append({**person, "online": bool(pages.get(other))})
        elif state == me: asked_them.append(person)
        else: asked_me.append(person)
    return dict(friends=friends, askedMe=asked_me, askedThem=asked_them, connected=True)

async def tell_all(event="friends-changed", payload=None):
    for group in pages.values():
        for page in group: await page.evaluate("([e, p]) => window.hear(e, p)", [event, payload])

def server(me):
    async def answer(source, cmd, raw):
        import json
        args = json.loads(raw)
        ok = lambda v=None: dict(ok=v)
        if cmd == "account_status":
            return ok(dict(signedIn=True, offline=False, ended=False, email=None, suggestedName=None, hasGooglePicture=False,
                           profile=dict(username=people[me]["username"], displayName=people[me]["displayName"], picture=None, since="2027-01-01T00:00:00Z")))
        if cmd == "list_friends": return ok(view(me))
        if cmd == "find_people": return ok([p for p in people.values() if p["username"].startswith(args["words"]) and p["id"] != me])
        if cmd in ("ask_to_be_friends", "answer_friend", "remove_friend", "block_person"):
            pair = frozenset((me, args["who"]))
            if cmd == "ask_to_be_friends": pairs[pair] = me
            elif cmd == "answer_friend" and args["yes"]: pairs[pair] = True
            else: pairs.pop(pair, None)
            asyncio.ensure_future(tell_all())
            return ok(False)
        if cmd == "pass_call_note":
            note, friend = args["note"], args["friend"]
            passed.append((people[me]["username"], note["kind"]))
            if note["kind"] in dropping: return ok()
            for page in list(pages.get(friend, [])):
                asyncio.ensure_future(page.evaluate("(p) => window.hear('call-note', p)", dict(friend=me, mine=False, note=note)))
            for page in list(pages.get(me, [])):
                if page != source["page"]:
                    asyncio.ensure_future(page.evaluate("(p) => window.hear('call-note', p)", dict(friend=friend, mine=True, note=note)))
            return ok()
        lists = ("list_games", "list_launchers", "running_games", "list_tags", "list_scan_folders")
        if cmd in lists: return ok([])
        if cmd == "list_downloads": return ok(dict(steamInstalled=False, downloads=[]))
        if cmd == "finding_progress": return ok(dict(running=False, label="", done=0, total=0))
        if cmd == "streaming_status": return ok(dict(sunshine=None, moonlightInstalled=False))
        if cmd == "find_games": return ok(dict(added=0, problems=[]))
        return ok()
    return answer

async def main():
    async with async_playwright() as pw:
        flags = ["--use-fake-device-for-media-stream", "--use-fake-ui-for-media-stream", "--autoplay-policy=no-user-gesture-required"]
        async def window(person):
            browser = await pw.chromium.launch(executable_path="/usr/bin/google-chrome", args=flags)
            context = await browser.new_context(viewport=dict(width=1280, height=800), permissions=["microphone"])
            page = await context.new_page()
            page.errors = []
            page.on("pageerror", lambda e: page.errors.append(str(e)))
            await page.expose_binding("server", server(person["id"]))
            await page.add_init_script(TAURI)
            await page.goto("http://localhost:1420")
            pages.setdefault(person["id"], []).append(page)
            await page.get_by_role("button", name="Friends", exact=True).click()
            await tell_all()
            return page
        card = lambda page, who: page.get_by_label(f"Call with {who}")
        async def shows(page, who, text, wait=15000):
            try: await card(page, who).get_by_text(text).wait_for(timeout=wait); return True
            except Exception: return False
        async def gone(page, who):
            try: await card(page, who).wait_for(state="detached", timeout=15000); return True
            except Exception: return False
        async def sound(page):
            return await page.evaluate("""async () => { const p = window.peers.at(-1); const read = async () => {
                let e = 0, n = 0; (await p.getStats()).forEach((s) => { if (s.type === 'inbound-rtp') { e = s.totalAudioEnergy; n = s.packetsReceived; } }); return [e, n]; };
                const a = await read(); await new Promise((r) => setTimeout(r, 2500)); const b = await read(); return { energy: b[0] - a[0], packets: b[1] - a[1] }; }""")
        async def picture(page, name):
            if PICTURES:
                await page.wait_for_timeout(400)
                await page.screenshot(path=f"{PICTURES}/{name}.png")

        ada, ben = await window(ADA), await window(BEN)
        print("\nBecoming friends")
        await ada.get_by_label("Their username").fill("ben")
        await ada.get_by_role("button", name="Find", exact=True).click()
        await ada.get_by_role("button", name="Add friend").click()
        await ben.get_by_text("wants to be your friend").wait_for()
        await picture(ben, "1-request")
        await ben.get_by_role("button", name="Accept").click()
        await ada.get_by_role("button", name="Call Ben").wait_for()
        check("both have each other", await ben.get_by_role("button", name="Call Ada").is_enabled())
        await picture(ada, "2-friends")

        print("\nA call")
        await ada.get_by_role("button", name="Call Ben").click()
        check("it says it is calling", await shows(ada, "Ben", "Calling…"))
        check("it rings at the other end", await shows(ben, "Ada", "is calling you"))
        await picture(ben, "3-ringing")
        await ben.get_by_role("button", name="Answer").click()
        check("they are connected", await shows(ada, "Ben", "00:0") and await shows(ben, "Ada", "00:0"))
        a, b = await asyncio.gather(sound(ada), sound(ben))
        check("Ada hears Ben", a["energy"] > 0.001 and a["packets"] > 50, a)
        check("Ben hears Ada", b["energy"] > 0.001 and b["packets"] > 50, b)
        heard = await ada.wait_for_function("document.querySelector('[data-speaking=true]')", timeout=8000)
        check("it shows who is speaking", bool(heard))
        await picture(ada, "4-talking")
        await ben.get_by_role("button", name="Mute").click()
        check("Ada sees that Ben is muted", await shows(ada, "Ben", "muted"))
        await ada.wait_for_timeout(600)
        a = await sound(ada)
        check("and hears nothing of him", a["energy"] < 0.00001, a)
        await ben.get_by_role("button", name="Mute").click()
        await ada.wait_for_timeout(600)
        a = await sound(ada)
        check("until he unmutes", a["energy"] > 0.001, a)
        await ben.get_by_role("button", name="Hang up").click()
        check("hanging up ends it for both", await gone(ada, "Ben") and await gone(ben, "Ada"))
        mics = await ada.evaluate("window.peers.at(-1).connectionState + window.peers.at(-1).getSenders().map(s => s.track?.readyState)")
        check("the microphone is let go", mics == "closedended", mics)

        print("\nCalls that don't come about")
        await ada.get_by_role("button", name="Call Ben").click()
        await shows(ben, "Ada", "is calling you")
        await ben.get_by_role("button", name="Decline").click()
        await ada.get_by_text("Ben can't talk right now.").wait_for()
        check("declining tells the caller kindly", await gone(ada, "Ben") and await gone(ben, "Ada"))
        await ben.get_by_role("button", name="Call Ada").click()
        await shows(ada, "Ben", "is calling you")
        await ben.get_by_role("button", name="Hang up").click()
        await ada.get_by_text("You missed a call from Ben.").wait_for()
        check("giving up counts as a missed call", await gone(ada, "Ben"))

        print("\nBoth call each other at once")
        await asyncio.gather(ada.get_by_role("button", name="Call Ben").click(), ben.get_by_role("button", name="Call Ada").click())
        check("they end up in one call", await shows(ada, "Ben", "00:0") and await shows(ben, "Ada", "00:0"))

        print("\nA third person, and a second PC")
        pairs[frozenset((BEN["id"], CY["id"]))] = True
        cy = await window(CY)
        await cy.get_by_role("button", name="Call Ben").click()
        await cy.get_by_text("Ben is in another call.").wait_for()
        check("a call doesn't disturb the one going on", await shows(ben, "Ada", "00:"))
        await ada.get_by_role("button", name="Hang up").click()
        await gone(ben, "Ada")
        ben2 = await window(BEN)
        await ada.get_by_role("button", name="Call Ben").click()
        check("both of Ben's PCs ring", await shows(ben, "Ada", "is calling you") and await shows(ben2, "Ada", "is calling you"))
        await ben2.get_by_role("button", name="Answer").click()
        check("the one he answers on gets the call", await shows(ben2, "Ada", "00:0") and await shows(ada, "Ben", "00:0"))
        check("and the other stops ringing", await gone(ben, "Ada"))
        await ada.get_by_role("button", name="Hang up").click()
        await gone(ben2, "Ada")
        pages[BEN["id"]].remove(ben2); await ben2.close()

        print("\nTrouble")
        await ada.evaluate("window.broken = true"); await ben.evaluate("window.broken = true")
        await ada.get_by_role("button", name="Call Ben").click()
        await shows(ben, "Ada", "is calling you")
        await ben.get_by_role("button", name="Answer").click()
        await ada.get_by_text("couldn't reach each other").wait_for(timeout=40000)
        check("networks that can't meet are explained", await gone(ada, "Ben") and await gone(ben, "Ada"))
        await picture(ada, "5-cannot-reach")
        await ada.evaluate("window.broken = false"); await ben.evaluate("window.broken = false")
        await ada.get_by_role("button", name="Call Ben").click()
        await shows(ben, "Ada", "is calling you"); await ben.get_by_role("button", name="Answer").click()
        await shows(ada, "Ben", "00:0")
        pages[BEN["id"]].clear(); await ben.close(); await tell_all()
        check("a PC that vanishes ends the call", await gone(ada, "Ben") if await shows(ada, "Ben", "Reconnecting", 20000) else False)
        await ada.get_by_text("was lost").wait_for()
        check("somebody offline can't be called", await ada.get_by_role("button", name="Call Ben").is_disabled())
        await ada.get_by_role("button", name="Test it").click()
        await ada.wait_for_function("Number(document.querySelector('[role=meter]')?.ariaValueNow) > 0.05", timeout=8000)
        check("the microphone test moves", True)
        await picture(ada, "6-microphone")
        await ada.get_by_role("button", name="Stop").click()
        await ada.get_by_role("button", name="Remove Ben").click()
        await ada.get_by_role("button", name="Remove", exact=True).click()
        await ada.get_by_text("No friends here yet").wait_for()
        check("a friend can be removed", True)
        for name, page in (("Ada", ada), ("Cy", cy)):
            check(f"no errors in {name}'s window", not page.errors, page.errors)
    print("\nEverything worked." if not failures else f"\n{failures} problem(s).")
    sys.exit(bool(failures))

asyncio.run(main())
