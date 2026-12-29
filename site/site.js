// Colors the code and adds the copy buttons, on every page. The pages read without it.
"use strict";

// Escapes text for HTML.
const safe = (text) => String(text).replace(/[&<>"]/g, (c) => `&#${c.charCodeAt(0)};`);

// Each language's tokens, as one pattern whose named groups are the classes in style.css.
const LIT = /(?<c>--.*)|(?<s>f?"(?:[^"\\]|\\.)*"|f?\[\[[^]*?\]\])|(?<k>\b(?:and|break|do|else|elseif|end|false|for|function|global|goto|if|in|is|local|nil|nonlocal|not|or|return|then|true|while)\b)|(?<n>\b\d[\d_.]*)|(?<f>\b\w+(?=\())/g;
const RUST = /(?<c>\/\/.*)|(?<s>"(?:[^"\\]|\\.)*")|(?<k>\b(?:as|const|crate|else|enum|fn|for|if|impl|let|match|mod|mut|pub|return|self|Self|struct|use|while)\b)|(?<n>\b\d[\d_]*)|(?<f>\b\w+!?(?=\())/g;
const REPORT = /(?<hint>= hint: .*)|(?<caret>\^+)/g;

function color(element, pattern) {
  let html = "", end = 0;
  const text = element.textContent;
  for (const match of text.matchAll(pattern)) {
    const [name] = Object.entries(match.groups).find(([, value]) => value !== undefined);
    // The fields in an f-string's braces are code, so they keep the color of code.
    const token = /^f["[]/.test(match[0]) ? safe(match[0]).replace(/(?<!\{)\{[^{}]+\}(?!\})/g, `<span class="v">$&</span>`) : safe(match[0]);
    html += `${safe(text.slice(end, match.index))}<span class="${name}">${token}</span>`;
    end = match.index + match[0].length;
  }
  element.innerHTML = html + safe(text.slice(end));
}

for (const code of document.querySelectorAll(".code code")) {
  color(code, code.parentElement.dataset.language === "rust" ? RUST : LIT);
}
for (const samp of document.querySelectorAll(".run samp")) color(samp, REPORT);

for (const shell of document.querySelectorAll(".shell")) {
  const button = document.createElement("button");
  button.type = "button";
  button.textContent = "Copy";
  button.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(shell.querySelector("code").textContent);
      button.textContent = "Copied";
    } catch {
      button.textContent = "Press Ctrl+C";
      getSelection().selectAllChildren(shell.querySelector("code"));
    }
    setTimeout(() => { button.textContent = "Copy"; }, 2000);
  });
  shell.append(button);
}
