// The navigation of every page on a narrow screen: a button that opens and closes the list of links.

export function menu() {
  const button = document.querySelector('#menu-toggle');
  const nav = document.querySelector('.nav');
  const set = (open) => {
    nav.toggleAttribute('data-open', open);
    button.setAttribute('aria-expanded', String(open));
  };
  button.addEventListener('click', () => set(!nav.hasAttribute('data-open')));
  nav.addEventListener('click', (e) => { if (e.target.closest('a')) set(false); });
  addEventListener('pointerdown', (e) => { if (!nav.contains(e.target)) set(false); });
  addEventListener('keydown', (e) => {
    if (e.key !== 'Escape' || !nav.hasAttribute('data-open')) return;
    set(false);
    button.focus();
  });
}
