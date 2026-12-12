// Other people's cursors in the text, for an application that has several
// people edit it at once (the editing together is the application's; this
// only draws): each a bar in its colour with a flag atop it, which hovered
// shows its label, and what it has selected tinted. The application sends
// them all at once, placed in the text as it reads then (`showCursors`);
// between, they move along with the editor's own typing.

import { StateEffect, StateField } from "@codemirror/state";
import { Decoration, EditorView, WidgetType } from "@codemirror/view";

const setCursors = StateEffect.define();

class CursorWidget extends WidgetType {
  constructor(label, color) {
    super();
    this.label = label;
    this.color = color;
  }
  eq(other) {
    return other.label === this.label && other.color === this.color;
  }
  toDOM() {
    const cursor = document.createElement("span");
    cursor.className = "md-cursor";
    cursor.style.setProperty("--md-who", this.color);
    cursor.setAttribute("aria-hidden", "true");
    const flag = document.createElement("span");
    flag.className = "md-cursor-flag";
    cursor.append(flag);
    if (this.label) {
      const label = document.createElement("span");
      label.className = "md-cursor-label";
      label.textContent = this.label;
      cursor.append(label);
    }
    return cursor;
  }
  ignoreEvent() {
    return true;
  }
}

// `list`: { anchor, head, color, label } each, anchor and head in UTF-16
// units.
function decorate(list, length) {
  const ranges = [];
  for (const { anchor, head, color, label } of list) {
    if (!(anchor >= 0 && head >= 0 && anchor <= length && head <= length)) continue;
    const from = Math.min(anchor, head);
    const to = Math.max(anchor, head);
    const style = `--md-who: ${String(color)}`;
    if (from < to) ranges.push(Decoration.mark({ class: "md-cursor-selection", attributes: { style } }).range(from, to));
    const widget = new CursorWidget(label == null ? "" : String(label), String(color));
    ranges.push(Decoration.widget({ widget, side: 1 }).range(head));
  }
  return Decoration.set(ranges, true);
}

// The extension, for an editor's list.
export const cursorsField = StateField.define({
  create: () => Decoration.none,
  update(shown, tr) {
    for (const effect of tr.effects) {
      if (effect.is(setCursors)) return decorate(effect.value, tr.state.doc.length);
    }
    return tr.docChanged ? shown.map(tr.changes) : shown;
  },
  provide: (field) => EditorView.decorations.from(field),
});

// Shows `list` in place of the cursors there were.
export function showCursors(view, list) {
  view.dispatch({ effects: setCursors.of(Array.isArray(list) ? list : []) });
}

// The editor's own selection, for the application to pass on: `onMoved`
// runs (at most every 100 ms) once it moves, or focus comes or goes, and
// `selectionOf` says where it is. `stop` once the editor goes.
export function watchSelection(onMoved) {
  let timer = null;
  let stopped = false;
  const extension = EditorView.updateListener.of((update) => {
    if (stopped || timer || !(update.selectionSet || update.docChanged || update.focusChanged)) return;
    timer = setTimeout(() => {
      timer = null;
      if (!stopped) onMoved();
    }, 100);
  });
  return {
    extension,
    stop() {
      stopped = true;
      clearTimeout(timer);
    },
  };
}

// [anchor, head] of the main selection, in UTF-16 units; null when the
// editor doesn't have focus.
export function selectionOf(view) {
  if (!view.hasFocus) return null;
  const { anchor, head } = view.state.selection.main;
  return [anchor, head];
}
