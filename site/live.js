// Runs the web apps in the page, each above its code. Lunite is the WebAssembly module
// apps/lunite.wasm, which `cargo xtask apps` builds from crates/lunite/examples/web/page.rs. This
// file does what a browser and the network do for the server in that folder. Until the module has
// loaded, and where it can't, a picture of each app's page stays in its place.
"use strict";

// What the page says about each app. The scripts are read now, before a browser can translate them.
const apps = [...document.querySelectorAll(".window")].map((box) => {
  const code = box.closest(".example").querySelector(".code");
  const { pathname, search } = new URL(`http://${box.dataset.address}`);
  return {
    box,
    name: code.dataset.file,
    script: code.textContent,
    title: box.firstElementChild.title,
    // The forms that led to the page in the picture, and the address of that page.
    forms: box.dataset.forms?.split(" ") ?? [],
    address: pathname + search,
  };
});

// Starts a script in an instance of the module, and returns a function that sends the app a request
// and gives its answer. session.rs, beside page.rs, says what the two sides write to each other.
async function start(module, name, script) {
  const { main, memory } = (await WebAssembly.instantiate(module)).exports;
  const read = () => {
    const bytes = [];
    for (let byte = main(0, 0); byte !== 0; byte = main(0, 0)) bytes.push(byte);
    return new TextDecoder().decode(new Uint8Array(bytes));
  };
  const [place, length] = read().split(" ").map(Number);
  const send = (text) => {
    const now = Math.floor(Date.now() / 1000);
    const bytes = new TextEncoder().encode(`${now}\n${text}`).subarray(0, length - 1);
    const input = new Uint8Array(memory.buffer, place, length);
    input.set(bytes);
    input[bytes.length] = 0;
    return read();
  };
  send(`${name}\n${script}`);
  return send;
}

// Does what a browser does with a request: sends it, goes where the answer says, and gives the
// page.
function visit(send, method, address, form = "") {
  const answer = send(`${method} ${address} HTTP/1.1\r\nContent-Length: ${form.length}\r\n\r\n${form}`);
  const end = answer.indexOf("\r\n\r\n");
  const next = /^Location: (.+)$/m.exec(answer.slice(0, end));
  return next ? visit(send, "GET", next[1]) : answer.slice(end + 4);
}

// The program inside each window. It shows each page that it gets, and sends back what a form asks.
function inside() {
  const controls = () => [...document.querySelectorAll("button, input")].reverse();
  addEventListener("message", ({ source, data }) => {
    if (source !== parent) return;
    // The control in use keeps the focus. A new item comes before the field that added it, so the
    // controls are counted from the end.
    const focus = controls().indexOf(document.activeElement);
    document.body.replaceWith(new DOMParser().parseFromString(data, "text/html").body);
    const control = controls()[focus];
    if (!control) return;
    // It stays in sight, with the line under it. Only this window scrolls, not the page around it.
    control.focus({ preventScroll: true });
    scrollBy(0, Math.max(0, control.getBoundingClientRect().bottom + 60 - innerHeight));
  });
  addEventListener("submit", (event) => {
    event.preventDefault();
    const form = String(new URLSearchParams(new FormData(event.target, event.submitter)));
    parent.postMessage(event.target.method === "get" ? ["GET", `/?${form}`] : ["POST", "/", form], "*");
  });
}

// Puts an app in its window, in place of the picture, or of the same app after a crash.
async function run(app, module) {
  const send = await start(module, app.name, app.script);
  for (const form of app.forms) visit(send, "POST", "/", form);
  let address = app.address;
  const first = visit(send, "GET", address);

  // An app's page can't reach this one. The sandbox gives the frame an origin of its own, and the
  // policy lets it load nothing, and run nothing but the program above.
  const frame = document.createElement("iframe");
  const nonce = crypto.randomUUID();
  frame.title = app.title;
  frame.hidden = true;
  frame.sandbox = "allow-scripts allow-forms";
  frame.srcdoc = `<!DOCTYPE html>
<html lang="en">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'nonce-${nonce}'">
<style>${visit(send, "GET", "/style.css")}</style>
<script nonce="${nonce}">(${inside})();</script>`;
  const show = (page) => frame.contentWindow.postMessage(page, "*");
  const go = (method, to, form) => {
    address = to;
    try {
      show(visit(send, method, to, form));
    } catch {
      // The module crashed, and takes no more calls.
      run(app, module);
    }
  };
  addEventListener("message", ({ source, data }) => {
    if (source === frame.contentWindow) go(...data);
  });
  app.box.append(frame);
  await new Promise((loaded) => { frame.addEventListener("load", loaded); });
  show(first);

  const reload = document.createElement("button");
  reload.type = "button";
  reload.textContent = "Reload";
  reload.setAttribute("aria-label", `Reload ${app.name}`);
  reload.addEventListener("click", () => go("GET", address));
  for (const old of [...app.box.children]) if (old !== frame) old.remove();
  frame.before(reload);
  frame.hidden = false;
  app.box.dataset.address = `${app.name}, running here`;
}

// The module loads once a reader comes within a screen of the examples.
const near = new IntersectionObserver(async (entries) => {
  if (!entries.some((entry) => entry.isIntersecting)) return;
  near.disconnect();
  // This file and the module have to agree, so a browser asks whether its copy is still the newest.
  const bytes = await (await fetch("apps/lunite.wasm", { cache: "no-cache" })).arrayBuffer();
  const module = await WebAssembly.compile(bytes);
  await Promise.all(apps.map((app) => run(app, module)));
  const size = (bytes.byteLength / 1e6).toFixed(2);
  document.querySelector("#running").textContent = `The apps are running in this page now: add an item, vote, or pick a day. Lunite and the program that runs them are ${size} MB of WebAssembly.`;
}, { rootMargin: "100%" });
near.observe(document.querySelector("#examples").closest("section"));
