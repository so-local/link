// Tells the page of a paste of `text` where its focus is, as a browser
// does, so an editor takes it in its own way. Says where it's to go: `taken`
// by the page, still to be typed in the `field` with the focus or in another
// site's `frame`, or `nowhere`, with no field focused.
(text) => {
  let doc = document;
  let e;
  for (;;) {
    e = doc.activeElement ?? doc;
    while (e.shadowRoot?.activeElement) e = e.shadowRoot.activeElement;
    if (!('contentDocument' in e)) break;
    if (!e.contentDocument) return 'frame';
    doc = e.contentDocument;
  }
  const clipboardData = new DataTransfer();
  clipboardData.setData('text/plain', text);
  const left = e.dispatchEvent(new ClipboardEvent('paste', {
    clipboardData, bubbles: true, cancelable: true, composed: true,
  }));
  if (!left) return 'taken';
  const untyped = /^(button|checkbox|color|file|hidden|image|radio|range|reset|submit)$/;
  const field = e.tagName === 'TEXTAREA' || (e.tagName === 'INPUT' && !untyped.test(e.type));
  const takes = field ? !e.readOnly && !e.disabled : e.isContentEditable || doc.designMode === 'on';
  return takes ? 'field' : 'nowhere';
}
