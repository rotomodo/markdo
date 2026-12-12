// Find (and replace) in the editor (@codemirror/search): its panel and the
// matches it marks. Spread into its EditorView.theme.

// The amber matches are marked with.
export const WARN = "light-dark(oklch(0.58 0.13 70), oklch(0.82 0.12 80))";

export const SEARCH_THEME = {
  ".cm-searchMatch": {
    backgroundColor: `color-mix(in oklch, ${WARN} 28%, transparent)`,
    outline: `1px solid color-mix(in oklch, ${WARN} 60%, transparent)`,
  },
  ".cm-searchMatch.cm-searchMatch-selected": { backgroundColor: `color-mix(in oklch, ${WARN} 55%, transparent)` },

  // The panel.
  ".cm-panels": { backgroundColor: "var(--md-layer)", color: "var(--md-text)" },
  ".cm-panels.cm-panels-top": { borderBottom: "1px solid var(--md-border)" },
  ".cm-panels.cm-panels-bottom": { borderTop: "1px solid var(--md-border)" },
  ".cm-panel.cm-search": { padding: "6px 28px 6px 8px", fontFamily: "inherit", fontSize: "12px" },
  ".cm-panel.cm-search label": { fontSize: "12px", color: "var(--md-text-2)" },
  ".cm-textfield": {
    backgroundColor: "var(--md-bg)",
    color: "var(--md-text)",
    border: "1px solid var(--md-border)",
    borderRadius: "var(--md-radius-sm, 6px)",
    padding: "2px 6px",
    fontSize: "12px",
  },
  ".cm-textfield:focus": { outline: "none", borderColor: "var(--md-accent)" },
  ".cm-button": {
    backgroundImage: "none",
    backgroundColor: "var(--md-bg)",
    color: "var(--md-text)",
    border: "1px solid var(--md-border)",
    borderRadius: "var(--md-radius-sm, 6px)",
    padding: "2px 8px",
    fontSize: "12px",
  },
  ".cm-button:hover": { backgroundColor: "var(--md-layer-hover)" },
  ".cm-panel.cm-search [name=close]": { color: "var(--md-muted)", fontSize: "16px", right: "8px" },
};
