// markdo.css, put in the page once, from beside this script: the editor's
// and the reader's look. An application that puts it in itself (a
// `<link id="markdo-css">` of its own) keeps that one. This runs from a
// chunk in chunks/, or from editor.js or reader.js if a bundler has folded
// the chunks back into them.

const HREF = new URL(
  new URL(import.meta.url).pathname.includes("/chunks/") ? "../markdo.css" : "./markdo.css",
  import.meta.url,
).href;

export function addStyles() {
  if (document.getElementById("markdo-css")) return;
  const link = document.createElement("link");
  link.id = "markdo-css";
  link.rel = "stylesheet";
  link.href = HREF;
  document.head.prepend(link);
}
