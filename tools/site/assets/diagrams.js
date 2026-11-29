/* Mermaid diagrams: drawn lazily as they scroll near, redrawn when the theme changes.
   `#render-all` parses every diagram and writes a JSON report (tools/spike/render_check.py). */
(function () {
  if (!window.mermaid) { return; }
  var root = document.documentElement;
  var nodes = Array.prototype.slice.call(document.querySelectorAll('pre.mermaid'));
  nodes.forEach(function (n) { n.setAttribute('data-src', n.textContent); });

  function css(name) { return getComputedStyle(root).getPropertyValue(name).trim(); }
  function setup() {
    var dark = root.getAttribute('data-theme') === 'dark' ||
      (root.getAttribute('data-theme') !== 'light' && window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches);
    var fg = css('--fg'), muted = css('--muted'), panel = css('--panel'), soft = css('--accent-soft'),
      accent = css('--accent'), rule = css('--rule-strong'), code = css('--code-bg');
    mermaid.initialize({
      startOnLoad: false, securityLevel: 'strict', theme: 'base', darkMode: dark,
      fontFamily: css('--f-text'),
      flowchart: { htmlLabels: true, curve: 'basis' },
      themeVariables: {
        background: panel, primaryColor: soft, primaryBorderColor: accent, primaryTextColor: fg,
        secondaryColor: code, secondaryBorderColor: rule, secondaryTextColor: fg,
        tertiaryColor: panel, tertiaryBorderColor: rule, tertiaryTextColor: fg,
        lineColor: muted, textColor: fg, mainBkg: soft, nodeBorder: accent, clusterBkg: code, clusterBorder: rule,
        titleColor: fg, edgeLabelBackground: panel, actorBkg: soft, actorBorder: accent, actorTextColor: fg,
        signalColor: fg, signalTextColor: fg, labelBoxBkgColor: code, labelBoxBorderColor: rule, labelTextColor: fg,
        noteBkgColor: code, noteBorderColor: rule, noteTextColor: fg, activationBkgColor: code,
        fontSize: '14px',
        xyChart: { backgroundColor: panel, titleColor: fg, xAxisLabelColor: muted, yAxisLabelColor: muted,
          xAxisTitleColor: muted, yAxisTitleColor: muted, xAxisLineColor: rule, yAxisLineColor: rule,
          xAxisTickColor: rule, yAxisTickColor: rule, plotColorPalette: [accent, css('--sev-2'), css('--sev-0'), muted].join(',') }
      }
    });
  }
  setup();

  var queue = Promise.resolve(), seq = 0;
  function draw(list) {
    list.forEach(function (n) {
      queue = queue.then(function () {
        if (n.getAttribute('data-processed') || n.classList.contains('err')) { return; }
        var id = 'gxd' + (++seq);
        return mermaid.render(id, n.getAttribute('data-src')).then(function (r) {
          n.innerHTML = r.svg; n.setAttribute('data-processed', 'true');
          if (r.bindFunctions) { r.bindFunctions(n); }
        }, function () {
          n.classList.add('err'); n.textContent = n.getAttribute('data-src');
          var stray = document.getElementById('d' + id); if (stray) { stray.remove(); }
        });
      });
    });
  }

  if (location.hash === '#render-all') {
    var report = [];
    Promise.all(nodes.map(function (n) {
      var id = n.parentNode.id;
      return mermaid.parse(n.getAttribute('data-src')).then(function () { report.push({ id: id, ok: true }); },
        function (e) { report.push({ id: id, ok: false, msg: String(e && e.message || e).slice(0, 300) }); });
    })).then(function () {
      var out = document.createElement('pre'); out.id = 'render-report'; out.textContent = JSON.stringify(report);
      document.body.appendChild(out);
    });
    return;
  }

  var io = null;
  function watch() {
    if (!('IntersectionObserver' in window)) { draw(nodes); return; }
    io = new IntersectionObserver(function (entries) {
      draw(entries.filter(function (e) { return e.isIntersecting; }).map(function (e) { io.unobserve(e.target); return e.target; }));
    }, { rootMargin: '1200px 0px' });
    nodes.forEach(function (n) { io.observe(n); });
  }
  watch();
  window.addEventListener('beforeprint', function () { draw(nodes); });
  // A diagram in a closed fold draws when the fold opens (the observer catches it too).
  document.querySelectorAll('details.fold').forEach(function (d) {
    d.addEventListener('toggle', function () {
      if (d.open) { draw(Array.prototype.slice.call(d.querySelectorAll('pre.mermaid:not([data-processed])'))); }
    });
  });

  document.addEventListener('gx-theme', function () {
    queue = queue.then(function () {
      setup();
      if (io) { io.disconnect(); }
      nodes.forEach(function (n) {
        n.removeAttribute('data-processed'); n.classList.remove('err'); n.textContent = n.getAttribute('data-src');
      });
      watch();
    });
  });
})();
