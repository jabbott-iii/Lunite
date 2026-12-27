// Draws the charts on the front page from the rows of its table, which hold every number.
"use strict";

const table = document.querySelector("#numbers");
// Each row: the language's name, its version, and its numbers, from the time to start on.
const languages = [...table.tBodies[0].rows].map((row) => {
  const [name, , ...cells] = [...row.cells].map((cell) => cell.textContent);
  const [start, memory, ...rest] = cells.map((cell) => Number(cell.replaceAll(",", "")));
  return { name, start, memory, programs: rest.slice(0, -1) };
});
const PROGRAMS = ["All five", ...[...table.tHead.rows[0].cells].slice(4, -1).map((cell) => cell.textContent.replace(/, ms$/, ""))];
const JIT = ["LuaJIT", "Node.js"];
const mean = (values) => Math.exp(values.reduce((sum, v) => sum + Math.log(v), 0) / values.length);
const show = (value, digits = value < 20 ? 1 : 0) =>
  value.toLocaleString("en-US", { minimumFractionDigits: digits, maximumFractionDigits: digits });

// Draws a bar for each language, the shortest first, with `digits` decimals in each value.
function draw(name, measure, unit, digits) {
  const rows = languages.map((language) => [language.name, measure(language)]).sort((a, b) => a[1] - b[1]);
  const most = rows.at(-1)[1];
  const ours = rows.find(([language]) => language === "Lunite")[1];
  document.querySelector(`[data-chart=${name}]`).innerHTML = rows.map(([language, value]) => {
    const ratio = value < ours ? `Lunite’s is ${show(ours / value)} times this` : `${show(value / ours)} times Lunite’s`;
    const tip = language === "Lunite" ? "" : `<span class="tip">${show(value)} ${unit}: ${ratio}</span>`;
    return `<div class="row${language === "Lunite" ? " ours" : ""}"><span class="name">${language}${JIT.includes(language) && name === "time" ? " <small>JIT</small>" : ""}</span><span class="track"><i style="width:${(100 * value) / most}%"></i></span><span class="value">${show(value, digits)}</span>${tip}</div>`;
  }).join("");
}

draw("start", (language) => language.start, "ms", 1);
draw("memory", (language) => language.memory, "MB", 1);

const picker = document.querySelector(".picker");
picker.innerHTML = PROGRAMS.map((label, i) => `<button type="button" value="${i}">${label}</button>`).join("");
function pick(program) {
  for (const button of picker.children) button.setAttribute("aria-pressed", button.value === String(program));
  draw("time", ({ programs }) => (program === 0 ? mean(programs) : programs[program - 1]), "ms");
}
picker.addEventListener("click", (event) => {
  if (event.target.value) pick(Number(event.target.value));
});
pick(0);
