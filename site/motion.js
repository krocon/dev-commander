(() => {
  'use strict';

  const root = document.documentElement;
  const reduced = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  if (!reduced) root.classList.add('dc-anim');

  /* Theme toggle */
  const THEME_KEY = 'dev-commander-site-theme';
  try {
    const saved = window.localStorage.getItem(THEME_KEY);
    if (saved === 'light' || saved === 'dark') root.setAttribute('data-theme', saved);
  } catch { /* ignore */ }

  const themeBtn = document.getElementById('theme-toggle');
  if (themeBtn) {
    themeBtn.addEventListener('click', () => {
      const cur = root.getAttribute('data-theme') || (window.matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark');
      const next = cur === 'dark' ? 'light' : 'dark';
      root.setAttribute('data-theme', next);
      try { window.localStorage.setItem(THEME_KEY, next); } catch { /* ignore */ }
    });
  }

  /* Header nav pill + scroll fallback */
  const header = document.getElementById('site-header');
  const nav = header && header.querySelector('nav');
  const pill = nav && nav.querySelector('.nav-pill');
  const links = nav ? [...nav.querySelectorAll('a[href^="#"]')] : [];
  const sections = links.map((a) => document.getElementById(a.hash.slice(1)));
  const progress = document.querySelector('.scroll-progress');
  const nativeScroll = CSS.supports('animation-timeline', 'scroll()');
  let activeLink = null;

  const placePill = () => {
    if (!pill || !activeLink) { if (pill) pill.style.opacity = '0'; return; }
    pill.style.opacity = '1';
    pill.style.width = `${activeLink.offsetWidth}px`;
    pill.style.transform = `translateX(${activeLink.offsetLeft}px)`;
  };

  let raf = 0;
  const onScroll = () => {
    raf = 0;
    const y = window.scrollY;
    if (header) header.classList.toggle('is-stuck', y > 8);
    if (progress && !nativeScroll) {
      const max = Math.max(1, document.documentElement.scrollHeight - window.innerHeight);
      progress.style.transform = `scaleX(${Math.min(1, Math.max(0, y / max))})`;
    }
    const line = window.innerHeight * 0.34;
    let found = null;
    sections.forEach((s, i) => { if (s && s.getBoundingClientRect().top <= line) found = links[i]; });
    if (found !== activeLink) {
      if (activeLink) activeLink.removeAttribute('aria-current');
      activeLink = found;
      if (activeLink) activeLink.setAttribute('aria-current', 'location');
      placePill();
    }
  };
  const schedule = () => { if (!raf) raf = window.requestAnimationFrame(onScroll); };
  window.addEventListener('scroll', schedule, { passive: true });
  window.addEventListener('resize', () => { placePill(); schedule(); });
  if (nav && 'ResizeObserver' in window) new ResizeObserver(placePill).observe(nav);
  onScroll();

  /* Choreographed IDE Showcase Stage */
  const DURATION = 5000;
  /* The themes step cross-fades through these. The first frame is the step's own screenshot
     (img/ide-light.png); the others are fetched the first time the step plays. */
  const THEME_STEP = 2;
  const THEME_MS = 1200;
  const THEMES = [
    { name: 'Islands Light' },
    { name: 'Solarized Light', src: 'img/theme-solarized-light.webp' },
    { name: 'Catppuccin Latte', src: 'img/theme-catppuccin-latte.webp' },
    { name: 'Dracula', src: 'img/theme-dracula.webp' },
    { name: 'Tokyo Night', src: 'img/theme-tokyo-night.webp' },
    { name: 'Nord', src: 'img/theme-nord.webp' },
  ];
  const STEPS = [
    { badge: 'dc-editor-core', key: 'callout0', box: { left: '22.3%', top: '12.0%', width: '73.2%', height: '56.0%' } },
    { badge: 'dc-ai · dc-acp', key: 'callout1', box: { left: '75.5%', top: '8.2%', width: '21.0%', height: '86.5%' } },
    { badge: THEMES[0].name, key: 'callout2', box: { left: '1.0%', top: '3.2%', width: '98.0%', height: '92.5%' }, duration: THEMES.length * THEME_MS },
    { badge: 'dc-git · Metro', key: 'callout3', box: { left: '3.8%', top: '47.1%', width: '92.5%', height: '49.9%' } },
  ];

  const stageViewport = document.querySelector('.ide-viewport');
  const calloutEl = document.getElementById('ide-callout');
  const shots = [...document.querySelectorAll('.ide-shot')];
  const pills = [...document.querySelectorAll('.mode-pill')];
  const rail = [...document.querySelectorAll('#ide-rail .rail-item')];
  const focusBox = document.getElementById('ide-focus-box');
  const badgeEl = document.getElementById('callout-badge');
  const textEl = document.getElementById('callout-text');
  const playToggle = document.getElementById('ide-play-toggle');
  const iconPause = playToggle && playToggle.querySelector('.icon-pause');
  const iconPlay = playToggle && playToggle.querySelector('.icon-play');
  const playLabel = playToggle && playToggle.querySelector('.play-label');
  const frame = document.getElementById('ide-frame');

  let playing = !reduced;
  let step = 0;
  let elapsed = 0;
  let lastTs = 0;
  let inView = true;
  let themeShots = null;
  let themeFrame = 0;

  function loadThemeShots() {
    if (themeShots || !stageViewport) return;
    themeShots = THEMES.slice(1).map((theme) => {
      const img = new Image();
      img.className = 'ide-theme-shot';
      img.alt = '';
      img.setAttribute('aria-hidden', 'true');
      img.decoding = 'async';
      img.src = theme.src;
      /* A frame is shown only once decoded, so a slow connection never fades in half an image. */
      img.decode().then(() => { img.dataset.ready = '1'; }, () => { /* frame is skipped */ });
      stageViewport.insertBefore(img, calloutEl);
      return img;
    });
  }

  function showThemeFrame(idx) {
    const prevTop = themeFrame - 1;
    themeFrame = idx;
    (themeShots || []).forEach((img, i) => {
      const on = i < idx;
      /* Frames stack, so each new one fades in over the previous and the base screenshot never
         shows through. Going back to the base, only the top frame fades; the ones under it cut. */
      img.classList.toggle('is-cut', !on && i !== prevTop);
      img.classList.toggle('is-on', on);
    });
    if (badgeEl && step === THEME_STEP) badgeEl.textContent = THEMES[idx].name;
  }

  function tickThemes() {
    if (step !== THEME_STEP || !themeShots) return;
    let want = Math.min(THEMES.length - 1, Math.floor(elapsed / THEME_MS));
    /* Hold the last decoded frame while a later one is still loading. */
    while (want > themeFrame && themeShots[want - 1].dataset.ready !== '1') want -= 1;
    if (want > themeFrame) showThemeFrame(want);
  }

  function applyStep(idx) {
    step = idx;
    /* Leaving the themes step from a later frame: its light base must not flash through the fade. */
    if (shots[THEME_STEP]) shots[THEME_STEP].classList.toggle('is-cut', idx !== THEME_STEP && themeFrame > 0);
    if (idx === THEME_STEP && playing) loadThemeShots();
    showThemeFrame(0);
    shots.forEach((img, i) => img.classList.toggle('is-active', i === idx));
    pills.forEach((btn, i) => {
      btn.classList.toggle('is-active', i === idx);
      btn.setAttribute('aria-selected', String(i === idx));
    });
    rail.forEach((li, i) => {
      li.classList.toggle('is-active', i === idx);
      if (i < idx) li.style.setProperty('--p', '1');
      else if (i > idx) li.style.setProperty('--p', '0');
    });
    const cfg = STEPS[idx];
    if (focusBox && cfg) {
      focusBox.style.left = cfg.box.left;
      focusBox.style.top = cfg.box.top;
      focusBox.style.width = cfg.box.width;
      focusBox.style.height = cfg.box.height;
    }
    if (badgeEl && cfg) {
      badgeEl.textContent = cfg.badge;
      /* Theme names change about once a second: keep them out of the callout's live region. */
      if (idx === THEME_STEP) badgeEl.setAttribute('aria-hidden', 'true');
      else badgeEl.removeAttribute('aria-hidden');
    }
    if (textEl && cfg) {
      textEl.setAttribute('data-i18n', cfg.key);
      if (window.__DC_I18N_GET__) textEl.textContent = window.__DC_I18N_GET__(cfg.key);
    }
  }

  function syncPlayBtn() {
    if (!playToggle) return;
    if (iconPause) iconPause.hidden = !playing;
    if (iconPlay) iconPlay.hidden = playing;
    const key = playing ? 'demoPause' : 'demoPlay';
    if (playLabel) {
      playLabel.setAttribute('data-i18n', key);
      playLabel.textContent = window.__DC_I18N_GET__ ? window.__DC_I18N_GET__(key) : (playing ? 'Pause' : 'Play');
    }
    const aKey = playing ? 'demoPauseAria' : 'demoPlayAria';
    playToggle.setAttribute('data-i18n-aria-label', aKey);
    if (window.__DC_I18N_GET__) playToggle.setAttribute('aria-label', window.__DC_I18N_GET__(aKey));
  }

  pills.forEach((btn, i) => btn.addEventListener('click', () => {
    elapsed = 0; applyStep(i);
    if (reduced) rail[i].style.setProperty('--p', '1');
  }));
  rail.forEach((li, i) => {
    const b = li.querySelector('button');
    if (b) b.addEventListener('click', () => {
      elapsed = 0; applyStep(i);
      if (reduced) rail[i].style.setProperty('--p', '1');
    });
  });
  if (playToggle) {
    playToggle.addEventListener('click', () => {
      playing = !playing; lastTs = performance.now(); syncPlayBtn();
      if (playing && step === THEME_STEP) loadThemeShots();
    });
  }
  if (frame && 'IntersectionObserver' in window) {
    new IntersectionObserver((es) => { inView = es[es.length - 1].isIntersecting; }, { threshold: 0.15 }).observe(frame);
  }

  const loop = (now) => {
    if (!lastTs) lastTs = now;
    const dt = Math.min(80, now - lastTs);
    lastTs = now;
    if (playing && inView && !document.hidden) {
      elapsed += dt;
      const duration = STEPS[step].duration || DURATION;
      const p = Math.min(1, elapsed / duration);
      if (rail[step]) rail[step].style.setProperty('--p', p.toFixed(4));
      tickThemes();
      if (elapsed >= duration) {
        elapsed = 0;
        applyStep((step + 1) % STEPS.length);
      }
    }
    window.requestAnimationFrame(loop);
  };
  applyStep(0);
  if (reduced && rail[0]) rail[0].style.setProperty('--p', '1');
  syncPlayBtn();
  window.requestAnimationFrame(loop);

  /* Capability pillar tabs */
  const pillarTabs = [...document.querySelectorAll('.pillar-tab')];
  const pillarPanels = [...document.querySelectorAll('.pillar-grid')];
  pillarTabs.forEach((tab) => {
    tab.addEventListener('click', () => {
      const target = tab.dataset.pillar;
      const swap = () => {
        pillarTabs.forEach((t) => {
          const on = t.dataset.pillar === target;
          t.classList.toggle('is-active', on);
          t.setAttribute('aria-selected', String(on));
        });
        pillarPanels.forEach((p) => { p.hidden = p.dataset.panel !== target; });
      };
      if (!reduced && document.startViewTransition) document.startViewTransition(swap);
      else swap();
    });
  });

  /* Scroll reveals */
  if (reduced || !('IntersectionObserver' in window)) {
    document.querySelectorAll('.reveal').forEach((el) => el.classList.add('is-in'));
  } else {
    const obs = new IntersectionObserver((entries) => {
      for (const e of entries) {
        if (!e.isIntersecting) continue;
        e.target.classList.add('is-in');
        obs.unobserve(e.target);
      }
    }, { rootMargin: '0px 0px -8% 0px', threshold: 0.08 });
    document.querySelectorAll('.reveal').forEach((el) => obs.observe(el));
  }
})();
