// What Enter does on part `e`, where the focus is, on a page the browser
// sends no keys: the page's scripts are told first, and may keep it. In a
// field it sends the form as the browser would.
(e) => {
  // The fields of which a form with no button to send it has at most one.
  const TYPED = /^(text|search|tel|url|email|password|date|month|week|time|datetime-local|number)$/;
  if (!e) return;
  const page = e.ownerDocument;
  const click = (one) => HTMLElement.prototype.click.call(one);
  const tell = (kind) => e.dispatchEvent(new KeyboardEvent(kind, { key: 'Enter', code: 'Enter',
    keyCode: 13, which: 13, bubbles: true, cancelable: true, composed: true }));
  if (tell('keydown') && tell('keypress')) {
    if (e.isContentEditable || e.tagName === 'TEXTAREA') {
      page.execCommand(e.isContentEditable ? 'insertParagraph' : 'insertLineBreak');
    } else if (e.matches('a[href],button,summary') ||
      (e.tagName === 'INPUT' && /^(button|submit|reset|image|file)$/.test(e.type))) {
      click(e);
    } else if (e.tagName === 'INPUT' && e.form) {
      const { form } = e;
      const all = [...e.getRootNode().querySelectorAll('button,input')]
        .filter((one) => one.form === form);
      const send = all.find((one) => /^(submit|image)$/.test(one.type));
      if (send) click(send);
      else if (all.filter((one) => one.tagName === 'INPUT' && TYPED.test(one.type)).length < 2) {
        HTMLFormElement.prototype.requestSubmit.call(form);
      }
    }
  }
  tell('keyup');
}
