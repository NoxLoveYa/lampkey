// The navigation: the mark that slides to the link of the page shown, and on a narrow screen the button that opens and closes
// the list of links.

import { motion } from './motion.js';

const SLIDE = 320; // ms

/** Puts the mark under the current link; returns `move()`, which slides it there from where it is. */
export function createMark() {
  const links = document.querySelector('.nav__links');
  const mark = links.querySelector('.nav__mark');
  const place = () => {
    const link = links.querySelector('[aria-current]');
    mark.style.opacity = link ? '1' : '0';
    if (link) Object.assign(mark.style, { left: `${link.offsetLeft}px`, top: `${link.offsetTop}px`, width: `${link.offsetWidth}px`, height: `${link.offsetHeight}px` });
  };
  place();
  links.dataset.marked = '';
  document.fonts.ready.then(place);
  new ResizeObserver(place).observe(links);
  return {
    move() {
      const a = mark.getBoundingClientRect();
      const seen = Number(getComputedStyle(mark).opacity);
      for (const old of mark.getAnimations()) old.cancel();
      place();
      if (motion.paused) return;
      const b = mark.getBoundingClientRect();
      const slides = seen > 0.1 && mark.style.opacity === '1' && a.width && b.width;
      mark.animate({
        opacity: [seen, Number(mark.style.opacity)],
        ...(slides ? { transform: [`translate(${a.left - b.left}px, ${a.top - b.top}px) scale(${a.width / b.width}, 1)`, 'none'] } : {}),
      }, { duration: SLIDE, easing: 'cubic-bezier(.3, .9, .25, 1)' });
    },
  };
}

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
