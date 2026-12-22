// The pages of the site without a page load: every address is a real file (cargo xtask site), and all of them hold the same
// document, so a click on a link inside the site only shows another section and writes the address. Back, Forward and the
// title follow. Links to other places, clicks with a modifier key and links with a target stay the browser's.

const sections = new Map([...document.querySelectorAll('.page')].map((s) => [s.id, s]));
const ids = [...sections.keys()]; // the order of the navigation
const main = document.querySelector('main');

// A page not made yet is lower than it was left. The room down to its place is held open, so the window goes there at once
// and stays the visitor's to move.
function hold(scroll) {
  main.style.minHeight = scroll ? `${scroll + innerHeight}px` : '';
  main.style.overflowAnchor = scroll ? 'none' : ''; // or else the browser follows what the page grows above
}

/** The page an address of this site names, or null. */
function pageOf(url) {
  if (url.origin !== location.origin) return null;
  const folder = new URL('./', location.href).pathname;
  if (!url.pathname.startsWith(folder)) return null;
  const name = url.pathname.slice(folder.length).replace(/\.html$/, '') || 'home';
  if (name === 'index') return 'home';
  return sections.has(name) && name !== 'home' ? name : name === 'home' && url.pathname === folder ? 'home' : null;
}

/**
 * change({ id, from, to, dir, scroll }): shows the section `to` of the page `id` instead of `from`, with the window at `scroll`.
 * dir: 1 when the new page lies to the right in the navigation, -1 to the left.
 */
export function createRouter(change) {
  let current = document.documentElement.dataset.page;
  history.scrollRestoration = 'manual'; // the browser would scroll before the page is as high as it was

  // The place in a page belongs to its entry in the history. It is written there a moment after the last scroll (a reload
  // reads it), and kept here at once: Back may come sooner than that.
  const places = new Map(); // entry id -> scroll
  const newId = () => Math.random().toString(36).slice(2);
  const entry = () => {
    if (!history.state?.id) history.replaceState({ ...history.state, id: newId() }, '');
    return history.state.id;
  };
  const placeOf = (state) => places.get(state?.id) ?? state?.scroll ?? 0;
  let timer = 0;
  const remember = () => {
    clearTimeout(timer);
    timer = 0;
    if (Math.round(history.state?.scroll ?? 0) !== Math.round(scrollY)) history.replaceState({ ...history.state, scroll: scrollY }, '');
  };
  addEventListener('scroll', () => {
    places.set(entry(), scrollY);
    clearTimeout(timer);
    timer = setTimeout(remember, 150);
  }, { passive: true });
  addEventListener('pagehide', remember);
  // a reload: back to where this entry was left, unless the visitor has scrolled already
  const left = placeOf(history.state);
  if (left && !scrollY) {
    hold(left);
    scrollTo({ top: left, behavior: 'instant' });
  }

  function show(id, scroll) {
    clearTimeout(timer);
    const from = current;
    current = id;
    const to = sections.get(id);
    document.documentElement.dataset.page = id;
    document.title = to.dataset.title;
    for (const link of document.querySelectorAll('[data-nav]')) {
      if (link.dataset.nav === id) link.setAttribute('aria-current', 'page');
      else link.removeAttribute('aria-current');
    }
    hold(scroll);
    change({ id, from: sections.get(from), to, dir: Math.sign(ids.indexOf(id) - ids.indexOf(from)), scroll });
    // a screen reader reads the heading out: the new page has been opened
    const heading = to.querySelector('h1');
    heading.tabIndex = -1;
    heading.focus({ preventScroll: true });
  }

  document.addEventListener('click', (e) => {
    if (e.defaultPrevented || e.button || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
    const link = e.target.closest?.('a[href]');
    if (!link || link.target || link.hasAttribute('download')) return;
    const url = new URL(link.href);
    const id = pageOf(url);
    if (!id || url.hash || url.search) return;
    e.preventDefault();
    if (id === current) {
      scrollTo({ top: 0 });
      return;
    }
    remember();
    history.pushState({ scroll: 0, id: newId() }, '', url);
    show(id, 0);
  });

  addEventListener('popstate', (e) => {
    const id = pageOf(new URL(location.href));
    if (id && id !== current) show(id, placeOf(e.state));
  });

  return {
    get current() { return current; },
    /** The page shown stands, or never will: the room held for it is given up. */
    stands: () => hold(0),
  };
}
