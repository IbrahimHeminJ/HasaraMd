// Mermaid for HasaraMd. Loaded on demand, only when a document has a diagram.
import mermaid from 'mermaid';

window.HasaraMermaid = {
  /** Render one diagram to SVG markup. Rejects with a readable message. */
  async render(id, source, dark, holder) {
    mermaid.initialize({
      startOnLoad: false,
      securityLevel: 'strict', // no scripts, no click handlers, sanitized labels
      suppressErrorRendering: true,
      theme: dark ? 'dark' : 'default',
      fontFamily: '"Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif',
    });
    return (await mermaid.render(id, source, holder)).svg;
  },
};
