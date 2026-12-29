// Draws the charts on the front page from the rows of its table, which hold every number.
"use strict";

const table = document.querySelector("#numbers");
const texts = (row) => [...row.cells].map((cell) => cell.textContent);
const LANGUAGES = texts(table.tHead.rows[0]).slice(1);
const OURS = LANGUAGES.indexOf("Lunite");

// The table's rows of one kind: each one's name, and its number for each language.
const rows = (kind) => [...table.querySelectorAll(`[data-row=${kind}]`)].map((row) => {
  const [name, ...numbers] = texts(row);
  return { name: name.replace(/, \w+$/, ""), numbers: numbers.map((text) => Number(text.replaceAll(",", ""))) };
});

const show = (value, digits = value < 20 ? 1 : 0) =>
  value.toLocaleString("en-US", { minimumFractionDigits: digits, maximumFractionDigits: digits });

function element(name, className, text = "") {
  const made = document.createElement(name);
  made.className = className;
  made.textContent = text;
  return made;
}

// Draws a bar for each item, the shortest first. The arrow keys move between the bars of a chart.
function draw(name, items) {
  const chart = document.querySelector(`[data-chart=${name}]`);
  const most = Math.max(...items.map((item) => item.value));
  items.sort((a, b) => a.value - b.value);
  chart.setAttribute("role", "list");
  chart.style.setProperty("--one", `${100 / most}%`);
  chart.replaceChildren(...items.map((item, i) => {
    const row = element("div", item.ours ? "row ours" : "row");
    row.setAttribute("role", "listitem");
    row.tabIndex = i === 0 ? 0 : -1;
    const track = element("span", "track");
    track.append(element("i", ""));
    track.firstChild.style.width = `${(100 * item.value) / most}%`;
    row.append(element("span", "name", item.name), track, element("span", "value", item.label), element("span", "tip", item.tip));
    return row;
  }));
}

for (const chart of document.querySelectorAll("[data-chart]")) {
  chart.addEventListener("keydown", (event) => {
    const next = { ArrowDown: "nextElementSibling", ArrowUp: "previousElementSibling" }[event.key];
    if (!next || !event.target[next]) return;
    event.preventDefault();
    event.target[next].focus();
  });
}

// The charts with a bar for each language.
for (const [name, unit] of [["start", "ms"], ["rest", "MB"], ["all", "ms"], ["work", "MB"]]) {
  const [{ numbers }] = rows(name);
  draw(name, numbers.map((value, i) => ({
    name: LANGUAGES[i],
    value,
    label: show(value, name === "all" ? 0 : 1),
    tip: i === OURS ? `${value} ${unit}` : `${value} ${unit}: Lunite’s is ${show(numbers[OURS] / value, 2)} times this`,
    ours: i === OURS,
  })));
}

// The chart with a bar for each program: Lunite's time as a multiple of another language's.
const programs = rows("program");
const [{ numbers: means }] = rows("all");
const picker = document.querySelector(".picker");
const summary = document.querySelector("#summary");
function pick(button) {
  for (const other of picker.children) other.setAttribute("aria-pressed", other === button);
  const language = button.textContent;
  const theirs = LANGUAGES.indexOf(language);
  draw("programs", programs.map(({ name, numbers }) => {
    const value = numbers[OURS] / numbers[theirs];
    return { name, value, label: `${show(value)}×`, tip: `Lunite ${show(numbers[OURS])} ms, ${language} ${show(numbers[theirs])} ms`, ours: true };
  }));
  summary.textContent = `Over all ${programs.length} programs, Lunite’s time is ${show(means[OURS] / means[theirs])} times ${language}’s.`;
}
picker.append(...LANGUAGES.filter((_, i) => i !== OURS).map((language) => {
  const button = element("button", "", language);
  button.type = "button";
  button.addEventListener("click", () => pick(button));
  return button;
}));
pick([...picker.children].find((button) => button.textContent === "Python"));
