/* gaussian site: theme toggle, search over titles and headings, on-page contents highlight. */
(function () {
  var root = document.documentElement;
  var base = document.body.getAttribute('data-root') || '';

  // Theme: system -> light -> dark -> system. Stored per viewer; works without storage.
  var btn = document.querySelector('.theme');
  function label() {
    var t = root.getAttribute('data-theme') || 'system';
    if (btn) { btn.querySelector('.lbl').textContent = t; btn.setAttribute('aria-label', 'Theme: ' + t); }
  }
  label();
  if (btn) {
    btn.addEventListener('click', function () {
      var t = root.getAttribute('data-theme');
      var next = !t ? 'light' : (t === 'light' ? 'dark' : null);
      if (next) { root.setAttribute('data-theme', next); } else { root.removeAttribute('data-theme'); }
      try { if (next) { localStorage.setItem('gx-theme', next); } else { localStorage.removeItem('gx-theme'); } } catch (e) { /* no storage */ }
      label();
      document.dispatchEvent(new CustomEvent('gx-theme'));
    });
  }
  if (window.matchMedia) {
    var mq = window.matchMedia('(prefers-color-scheme: dark)');
    var onSys = function () { if (!root.getAttribute('data-theme')) { document.dispatchEvent(new CustomEvent('gx-theme')); } };
    if (mq.addEventListener) { mq.addEventListener('change', onSys); }
  }

  // Phones: the contents tree starts folded.
  var wrap = document.querySelector('.navwrap');
  if (wrap && window.matchMedia && window.matchMedia('(max-width: 900px)').matches) { wrap.removeAttribute('open'); }
  var cur = document.querySelector('.side a[aria-current]');
  if (cur && cur.scrollIntoView && !(window.matchMedia && window.matchMedia('(max-width: 900px)').matches)) {
    var side = document.querySelector('.side');
    if (side) { side.scrollTop = Math.max(0, cur.offsetTop - side.clientHeight / 3); }
  }

  // Search: a small index of page titles and h2 headings, loaded on first use.
  var q = document.getElementById('q'), out = document.getElementById('results');
  var index = null, sel = -1;
  function load(cb) {
    if (index) { cb(); return; }
    if (window.GX_SEARCH) { index = window.GX_SEARCH; cb(); return; }
    var s = document.createElement('script');
    s.src = base + 'assets/search.js';
    s.onload = function () { index = window.GX_SEARCH || []; cb(); };
    document.head.appendChild(s);
  }
  function esc(s) { return s.replace(/[&<>"]/g, function (c) { return { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]; }); }
  function run() {
    var terms = q.value.toLowerCase().split(/\s+/).filter(Boolean);
    sel = -1;
    if (!terms.length) { out.hidden = true; out.innerHTML = ''; return; }
    var hits = [];
    index.forEach(function (p) {
      var t = p.t.toLowerCase();
      if (terms.every(function (w) { return t.indexOf(w) >= 0; })) { hits.push({ score: 0, title: p.t, sub: p.s, url: p.u }); }
      p.h.forEach(function (h) {
        var l = (h[0] + ' ' + p.t).toLowerCase();
        if (terms.every(function (w) { return l.indexOf(w) >= 0; })) { hits.push({ score: 1, title: h[0], sub: p.s + ' · ' + p.t, url: p.u + '#' + h[1] }); }
      });
    });
    hits.sort(function (a, b) { return a.score - b.score; });
    hits = hits.slice(0, 14);
    out.innerHTML = hits.length ? hits.map(function (h) {
      return '<li><a href="' + esc(base + h.url) + '">' + esc(h.title) + '<small>' + esc(h.sub) + '</small></a></li>';
    }).join('') : '<li class="none">No page title or heading matches.</li>';
    out.hidden = false;
  }
  function move(d) {
    var links = out.querySelectorAll('a');
    if (!links.length) { return; }
    if (sel >= 0) { links[sel].classList.remove('sel'); }
    sel = (sel + d + links.length) % links.length;
    links[sel].classList.add('sel');
    links[sel].scrollIntoView({ block: 'nearest' });
  }
  if (q && out) {
    q.addEventListener('focus', function () { load(function () {}); });
    q.addEventListener('input', function () { load(run); });
    q.addEventListener('keydown', function (e) {
      if (e.key === 'ArrowDown') { e.preventDefault(); move(1); }
      else if (e.key === 'ArrowUp') { e.preventDefault(); move(-1); }
      else if (e.key === 'Enter') {
        var links = out.querySelectorAll('a');
        var a = links[sel >= 0 ? sel : 0];
        if (a) { location.href = a.href; }
      } else if (e.key === 'Escape') { q.value = ''; run(); q.blur(); }
    });
    document.addEventListener('keydown', function (e) {
      if (e.key === '/' && document.activeElement !== q && !/input|textarea|select/i.test(document.activeElement.tagName)) { e.preventDefault(); q.focus(); }
    });
    document.addEventListener('click', function (e) { if (!e.target.closest('.search')) { out.hidden = true; } });
  }

  // On-page contents: mark the section being read.
  var tocLinks = Array.prototype.slice.call(document.querySelectorAll('.toc a'));
  if (tocLinks.length && 'IntersectionObserver' in window) {
    var byId = {};
    tocLinks.forEach(function (a) { byId[decodeURIComponent(a.getAttribute('href').slice(1))] = a; });
    var heads = Object.keys(byId).map(function (id) { return document.getElementById(id); }).filter(Boolean);
    var io = new IntersectionObserver(function (entries) {
      entries.forEach(function (en) {
        if (en.isIntersecting) {
          tocLinks.forEach(function (a) { a.classList.remove('on'); });
          var a = byId[en.target.id]; if (a) { a.classList.add('on'); }
        }
      });
    }, { rootMargin: '-60px 0px -70% 0px' });
    heads.forEach(function (h) { io.observe(h); });
  }
})();
