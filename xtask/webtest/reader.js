// Uses the website's front page as a reader would, for the harness's page, which runs each of
// `cases` and reports it. The server gives the files of `site/` under `/site/`, with the module
// that `cargo xtask apps` builds, so the apps in the page run as on the website.

// The widths of the page in px: a computer's and a phone's.
const WIDTHS = [1200, 375];

const text = async (address) => (await fetch(address)).text();
const parse = (html) => new DOMParser().parseFromString(html, "text/html");

// Fails unless `found`, which `what` names, is `expected`.
function same(what, found, expected) {
  if (found !== expected) throw new Error(`${what}\nexpected: ${expected}\nfound: ${found}`);
}

// Waits until `look` gives something, and returns it.
async function until(what, look) {
  for (const end = performance.now() + 20_000; performance.now() < end;) {
    const found = look();
    if (found) return found;
    await new Promise((next) => { setTimeout(next, 10); });
  }
  throw new Error(`waited 20 s for ${what}`);
}

// Opens a page in a frame that is `width` px wide, uses it, and closes it. `how` holds the frame's
// other properties.
async function open(width, how, use) {
  const frame = document.createElement("iframe");
  Object.assign(frame, how).style = `width: ${width}px; height: 800px`;
  const loaded = new Promise((done) => { frame.addEventListener("load", done, { once: true }); });
  // At the top of this page, since what is out of sight here is out of sight in the frame too.
  document.body.prepend(frame);
  await loaded;
  try {
    await use(frame.contentWindow);
  } finally {
    frame.remove();
  }
}

// An app in one of the page's windows, which a reader sees and clicks on.
class App {
  constructor(box) { this.box = box; }

  get frame() { return this.box.querySelector("iframe"); }

  get page() { return this.frame.contentDocument; }

  shown(selector) { return this.page.querySelector(selector)?.textContent.trim(); }

  // Waits until the app's page shows `expected` where `selector` leads.
  async shows(selector, expected) {
    await until(`"${expected}" in ${selector}`, () => this.shown(selector) === expected);
  }

  press(name) {
    const buttons = [...this.page.querySelectorAll("button")];
    buttons.find((button) => button.textContent.trim() === name).click();
  }

  // The button over the app's page, which asks for the page again.
  get reload() { return this.box.querySelector("button"); }

  get items() { return [...this.page.querySelectorAll("li button")]; }

  async add(item) {
    const count = this.items.length + 1;
    this.page.querySelector("input").value = item;
    this.press("Add");
    await until(`item ${count}`, () => this.items.length === count);
  }
}

// Opens the front page, goes to its examples, and gives `use` the page, its apps, and `watched`,
// which holds what the page did, and can crash an app.
async function read(width, use, how = { src: "/site/index.html" }) {
  await open(width, how, async (page) => {
    const watched = { crash: false, sandboxes: [], start: 0 };

    // The page's clock stands still, and it scrolls without an animation.
    page.Date.now = () => Date.UTC(2000, 1, 29);
    page.document.documentElement.style.scrollBehavior = "auto";

    // An app's frame has an origin of its own, so nothing here could look inside. The frame gets
    // this origin on top of what the page asks for.
    const { prototype } = page.HTMLIFrameElement;
    const { set } = Object.getOwnPropertyDescriptor(prototype, "sandbox");
    Object.defineProperty(prototype, "sandbox", {
      set(flags) {
        watched.sandboxes.push(flags);
        set.call(this, `${flags} allow-same-origin`);
      },
    });
    const { instantiate } = page.WebAssembly;
    page.WebAssembly.instantiate = async (module) => {
      const { main, memory } = (await instantiate(module)).exports;
      const call = () => {
        if (!watched.crash) return main(0, 0);
        watched.crash = false;
        throw new Error("a crash");
      };
      return { exports: { main: call, memory } };
    };

    // The page has drawn twice, and acted on what is in sight, before the reader moves.
    const drawn = () => new Promise((next) => { page.requestAnimationFrame(next); });
    await drawn();
    await drawn();
    watched.start = page.performance.now();
    page.document.querySelector("#examples").scrollIntoView();
    const status = page.document.querySelector("#running");
    await until("the apps", () => status.textContent.startsWith("The apps are running"));
    const apps = [...page.document.querySelectorAll(".window")].map((box) => new App(box));
    for (const app of apps) await until("an app's page", () => app.shown("h1"));
    await use({ page, apps, watched });
  });
}

function fits(page) {
  const { scrollWidth, clientWidth } = page.document.documentElement;
  same("the width of the page", scrollWidth, clientWidth);
}

// The colors that `css` names, such as "rgb(198, 212, 255)": the red, green, and blue of each, and
// how much of what is behind it the color covers.
const colors = (css) => [...css.matchAll(/rgba?\(([^)]+)\)/g)].map(([, numbers]) => {
  const [red, green, blue, cover = 1] = numbers.split(/[\s,/]+/).map(Number);
  return [red, green, blue, cover];
});

// `color` over the color `under`, which covers all that is behind it.
const over = ([red, green, blue, cover], under) =>
  [red, green, blue].map((part, i) => part * cover + under[i] * (1 - cover));

// How light a color is, as WCAG 2.2 defines its relative luminance.
function light(color) {
  const [red, green, blue] = color.map((part) => {
    const share = part / 255;
    return share <= 0.04045 ? share / 12.92 : ((share + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
}

const styleOf = (element, part) =>
  element.ownerDocument.defaultView.getComputedStyle(element, part);

// The colors that a text in a box with `style` can be on: one, or each color of a gradient. `under`
// gives the ones around the box. There are none on a picture, whose colors this can't read.
function ground({ backgroundColor, backgroundImage }, under) {
  if (backgroundImage.includes("url(")) return [];
  const layers = colors(backgroundImage === "none" ? backgroundColor : backgroundImage);
  if (layers.every(([, , , cover]) => cover === 1)) return layers;
  return layers.flatMap((layer) => under().map((color) => over(layer, color)));
}

const around = (element) =>
  element ? ground(styleOf(element), () => around(element.parentElement)) : [[255, 255, 255]];

// Fails when a text on the page is hard to read, which is when its contrast with a color that it is
// on is less than the 4.5 to 1 that WCAG 2.2 asks for at level AA. It returns the number of texts.
function readable({ document }) {
  let count = 0;
  const check = (text, style, grounds) => {
    const [color] = colors(style.color);
    for (const under of grounds) {
      const [dark, bright] = [light(over(color, under)), light(under)].sort((a, b) => a - b);
      const contrast = (bright + 0.05) / (dark + 0.05);
      if (contrast < 4.5) throw new Error(`"${text}" has a contrast of ${contrast.toFixed(2)}`);
    }
    count += 1;
  };
  for (const element of document.body.querySelectorAll("*:not(script, style)")) {
    if (!element.checkVisibility()) continue;
    const words = [...element.childNodes].filter((node) => node.nodeType === 3);
    const text = words.map((node) => node.data).join("").trim();
    if (text) check(text, styleOf(element), around(element));
    // The style sheet writes a text too, such as the name over a file.
    const before = styleOf(element, "::before");
    if (/[^\s"]/.test(before.content.replace(/^(none|normal)$/, ""))) {
      check(before.content, before, ground(before, () => around(element)));
    }
  }
  return count;
}

// Fails unless each part of the page that `selector` finds is as wide as the text of a section, and
// so in the middle of the page.
function wide({ document }, selector) {
  const place = (element) => {
    const { left, width } = element.getBoundingClientRect();
    return `${width.toFixed(1)} px wide, ${left.toFixed(1)} px from the left`;
  };
  const section = place(document.querySelector("main .wrap"));
  const parts = [...document.querySelectorAll(selector)];
  same(`the page has ${selector}`, parts.length > 0, true);
  for (const part of parts) same(`the place of a ${selector}`, place(part), section);
}

// An app whose page tries to run a script in each way that a page can, and whose form never ends.
const HOSTILE = `
function get()
  return [[
<title>Hostile</title>
<script>top.ran.push("script")</script>
<h1 onclick="top.ran.push('handler')">Hostile</h1>
<a href="javascript:top.ran.push('address')">Link</a>
<iframe srcdoc="<script>top.ran.push('frame')</script>"></iframe>
<form method="post"><button>Loop</button></form>
]]
end
return {get = get, post = function() while true do end end}
`;

const checks = {
  "starts the apps when a reader comes near, each with the page in its picture": (width) =>
    read(width, async ({ page, apps, watched }) => {
      const [module] = page.performance.getEntriesByType("resource")
        .filter(({ name }) => name.endsWith("/apps/lunite.wasm"));
      same("the module came after the reader", module.startTime >= watched.start, true);
      const { byteLength } = await (await fetch(module.name)).arrayBuffer();
      const status = page.document.querySelector("#running").textContent;
      const size = ` ${(byteLength / 1e6).toFixed(2)} MB of WebAssembly.`;
      same("the module's size", status.endsWith(size), true);

      const style = await text("/site/apps/style.css");
      const titles = { todo: "A to-do list", poll: "A poll", moon: "The moon on any day" };
      for (const [i, [name, title]] of Object.entries(titles).entries()) {
        const { box, frame, reload, page: shown } = apps[i];
        const saved = parse(await text(`/site/apps/${name}.html`));
        same(`the page of ${name}.lit`, shown.body.innerHTML, saved.body.innerHTML);
        same(`the style of ${name}.lit`, shown.querySelector("style").textContent, style);
        same(`the title of ${name}.lit`, frame.title, title);
        same(`the text over ${name}.lit`, box.dataset.address, `${name}.lit, running here`);
        same(`the button over ${name}.lit`, reload.textContent, "Reload");
        same("the label of that button", reload.ariaLabel, `Reload ${name}.lit`);
        same(`the sandbox of ${name}.lit`, watched.sandboxes[i], "allow-scripts allow-forms");
        const inSight = frame.offsetHeight > 0 && frame.offsetWidth === box.offsetWidth;
        same(`${name}.lit is in sight`, inSight, true);
      }
      fits(page);
    }),

  "shows every text in a color that stands out, and every part in the middle": (width) =>
    read(width, async ({ page, apps }) => {
      page.document.querySelector("details").open = true;
      same("the page has texts", readable(page) > 400, true);
      for (const app of apps) readable(app.frame.contentWindow);
      const parts = [".wrap", ".wrap > .card", ".cards", ".example", ".window", ".code", ".shell"];
      for (const part of parts) wide(page, `main ${part}`);
      fits(page);
      // The other pages have the same style sheet.
      for (const other of ["faq", "primer"]) {
        await open(width, { src: `/site/${other}/index.html` }, async (shown) => {
          same(`the page ${other} has texts`, readable(shown) > 50, true);
          fits(shown);
        });
      }
    }),

  "draws each bar as long as its number says": (width) =>
    read(width, async ({ page }) => {
      const graphs = [...page.document.querySelectorAll(".bars")];
      same("the graphs", graphs.length, 33);
      for (const graph of graphs) {
        const bars = [...graph.querySelectorAll("i")];
        const lengths = bars.map((bar) => bar.getBoundingClientRect().width);
        const longest = Math.max(...lengths);
        // The longest one leaves room for its number, and takes at least a quarter of the graph.
        same("the longest bar", longest > graph.offsetWidth / 4, true);
        for (const [i, bar] of bars.entries()) {
          const expected = Math.max(3, longest * Number(bar.style.getPropertyValue("--of")));
          same("a bar's length", Math.abs(lengths[i] - expected) < 0.5, true);
          const { left, right } = bar.nextElementSibling.getBoundingClientRect();
          const inside = left >= bar.getBoundingClientRect().right
            && right <= graph.getBoundingClientRect().right;
          same("a number has room", inside, true);
        }
      }
    }),

  "adds items to the list and ticks one off": (width) =>
    read(width, async ({ page, apps: [todo] }) => {
      const typed = `<b>Tea</b> & "milk"`;
      todo.page.querySelector("input").focus();
      page.scrollTo(0, 0);
      await todo.add(typed);
      same("the place in the page", page.scrollY, 0);
      same("the new item", todo.items[4].textContent.trim(), typed);
      same("the tags in the new item", todo.items[4].children.length, 0);
      same("the control in use", todo.page.activeElement, todo.page.querySelector("input"));
      await todo.shows("p", "4 of 5 left");
      todo.items[1].click();
      await todo.shows("p", "3 of 5 left");
      same("the tick", todo.items[1].getAttribute("aria-pressed"), "true");
      // The field stays in sight, however long the list gets.
      for (const item of ["Rice", "Salt", "Soap", "Tea"]) await todo.add(item);
      const { bottom } = todo.page.querySelector("input").getBoundingClientRect();
      same("the field is in sight", bottom < todo.frame.clientHeight, true);
      same("the place in the page", page.scrollY, 0);
    }),

  "counts a vote": (width) =>
    read(width, async ({ apps: [, poll] }) => {
      await poll.shows("p", "20 votes");
      poll.press("Titan");
      await poll.shows("p", "21 votes");
    }),

  "shows the moon on another day, after a reload too, and today": (width) =>
    read(width, async ({ apps: [, , moon] }) => {
      await moon.shows("h1", "July 20, 1969");
      moon.page.querySelector("input").value = "1968-12-24";
      moon.press("Show");
      await moon.shows("h1", "December 24, 1968");
      const { body } = moon.page;
      moon.reload.click();
      await until("the page again", () => moon.page.body !== body);
      same("the day", moon.shown("h1"), "December 24, 1968");
      // Without a day, the app shows the day on the page's clock.
      moon.page.querySelector("input").value = "";
      moon.press("Show");
      await moon.shows("h1", "February 29, 2000");
    }),

  "shows why a request failed, and goes on": (width) =>
    read(width, async ({ apps: [todo] }) => {
      todo.page.querySelector("input").value = "x".repeat(70_000);
      todo.press("Add");
      await todo.shows("h1", "Error");
      same("the reason", todo.shown("p"), "the request is too long");
      todo.reload.click();
      await todo.shows("p", "3 of 4 left");
    }),

  "starts an app again after a crash": (width) =>
    read(width, async ({ apps: [todo], watched }) => {
      await todo.add("Lost in the crash");
      watched.crash = true;
      todo.items[1].click();
      await todo.shows("p", "3 of 4 left");
      const held = [...todo.box.children].map((element) => element.localName);
      same("what the window holds", held.join(), "button,iframe");
      await todo.add("Added after the crash");
    }),

  "runs no script of an app's page, and stops an app that never ends": async (width) => {
    window.ran = [];
    const click = (page) => {
      for (const element of page.querySelectorAll("h1, a")) element.click();
    };
    // In a frame of its own, the page does run its scripts.
    const [, html] = /\[\[\n(.*)\]\]/s.exec(HOSTILE);
    await open(width, { srcdoc: html }, async (page) => {
      click(page.document);
      await until("the scripts", () => window.ran.length === 4);
      same("the scripts", window.ran.sort().join(), "address,frame,handler,script");
    });

    window.ran = [];
    const site = parse(await text("/site/index.html"));
    const base = site.createElement("base");
    base.href = "/site/";
    site.head.prepend(base);
    site.querySelector(".code code").textContent = HOSTILE;
    delete site.querySelector(".window").dataset.forms;
    await read(width, async ({ apps: [app] }) => {
      await app.shows("h1", "Hostile");
      click(app.page);
      app.press("Loop");
      await app.shows("h1", "Error");
      const reason = "instruction limit of 10000000 reached in one call (Limits::instructions)";
      same("the reason", app.shown("p"), reason);
      app.reload.click();
      await app.shows("h1", "Hostile");
      same("the scripts that ran", window.ran.join(), "");
    }, { srcdoc: `<!DOCTYPE html>${site.documentElement.outerHTML}` });
  },

  "shows the pictures without JavaScript": (width) =>
    open(width, { src: "/site/index.html", sandbox: "allow-same-origin" }, async (page) => {
      const { document } = page;
      // A script colors the code, so without one it is plain.
      same("the colors in the code", document.querySelectorAll(".code span").length, 0);
      const status = document.querySelector("#running").textContent;
      same("the text says so", status.endsWith("are pictures."), true);
      const pictures = [...document.querySelectorAll(".window iframe")];
      same("the pictures", pictures.length, 3);
      for (const picture of pictures) {
        picture.scrollIntoView();
        const saved = parse(await text(picture.src)).body.innerHTML;
        const shown = () => picture.contentDocument?.body?.innerHTML === saved;
        await until(`the picture ${picture.src}`, shown);
      }
      // Each of the 33 graphs has one for each language, and four also have one for the syntax that
      // is still to come.
      same("the bars in the graphs", document.querySelectorAll(".bars i").length, 33 * 4 + 4);
      same("the page has texts", readable(page) > 400, true);
      fits(page);
    }),
};

// The name of each case, and what runs it.
export const cases = WIDTHS.flatMap((width) => Object.entries(checks).map(
  ([name, check]) => [`site/index.html at ${width} px ${name}`, () => check(width)],
));
