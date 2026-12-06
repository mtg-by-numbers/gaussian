/* Mermaid diagrams: drawn lazily as they scroll near, redrawn when the theme changes.
   `#render-all` parses every diagram and writes a JSON report (tools/spike/render_check.py). */
(function () {
  if (!window.mermaid) { return; }
  var root = document.documentElement;
  var nodes = Array.prototype.slice.call(document.querySelectorAll('pre.mermaid'));
  nodes.forEach(function (n) { n.setAttribute('data-src', n.textContent); });

  function css(name) { return getComputedStyle(root).getPropertyValue(name).trim(); }
  var vocab = '';
  // The node vocabulary (docs/README.md "Diagram vocabulary"): step, data, store, decision, engine, key.
  // Its classDefs are added to every flowchart after its header, so a diagram's own classDef still wins.
  function classDefs() {
    var k = function (n) { return css('--dg-' + n); };
    return [
      'classDef step fill:' + k('step-fill') + ',stroke:' + k('step') + ',stroke-width:1.25px,color:' + css('--fg'),
      'classDef data fill:' + k('data-fill') + ',stroke:' + k('data') + ',stroke-width:1.25px,color:' + css('--fg'),
      'classDef store fill:' + k('data-fill') + ',stroke:' + k('data') + ',stroke-width:2px,color:' + css('--fg'),
      'classDef decision fill:' + k('decision-fill') + ',stroke:' + k('decision') + ',stroke-width:1.25px,color:' + css('--fg'),
      'classDef engine fill:' + k('engine-fill') + ',stroke:' + k('engine') + ',stroke-width:1.25px,stroke-dasharray:5 3,color:' + css('--muted'),
      'classDef key fill:' + k('key') + ',stroke:' + k('key') + ',stroke-width:1.25px,color:' + k('key-ink') + ',font-weight:600'
    ].join('\n');
  }
  function withVocab(src) {
    var lines = src.split('\n');
    for (var i = 0; i < lines.length; i++) {
      var t = lines[i].trim();
      if (/^(flowchart|graph)\b/.test(t)) { lines.splice(i + 1, 0, vocab); return lines.join('\n'); }
      if (t && !/^(%%|---)/.test(t) && !/^[a-zA-Z]+:/.test(t)) { break; }
    }
    return src;
  }
  function setup() {
    var dark = root.getAttribute('data-theme') === 'dark' ||
      (root.getAttribute('data-theme') !== 'light' && window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches);
    var fg = css('--fg'), muted = css('--muted'), panel = css('--panel'), bg = css('--bg'),
      rule = css('--rule-strong'), code = css('--code-bg'), edge = css('--dg-edge'), region = css('--dg-region'),
      step = css('--dg-step'), stepFill = css('--dg-step-fill'), data = css('--dg-data'), dataFill = css('--dg-data-fill'),
      dec = css('--dg-decision'), decFill = css('--dg-decision-fill');
    vocab = classDefs();
    mermaid.initialize({
      startOnLoad: false, securityLevel: 'strict', theme: 'base', darkMode: dark,
      fontFamily: css('--f-text'), fontSize: 14,
      flowchart: { htmlLabels: true, curve: 'basis', nodeSpacing: 34, rankSpacing: 46, padding: 14,
        diagramPadding: 10, useMaxWidth: true, wrappingWidth: 260 },
      // Sequence diagrams keep their own size (the figure scrolls sideways on a phone, see site.css) and 15 px type.
      sequence: { actorMargin: 56, boxMargin: 8, messageMargin: 34, mirrorActors: false, noteMargin: 10, useMaxWidth: false,
        actorFontSize: 15, messageFontSize: 15, noteFontSize: 15 },
      stateDiagram: { useMaxWidth: true },
      themeVariables: {
        background: panel, fontSize: '14px',
        // the default node is a step; cylinders read as data, diamonds and hexagons as decisions (themeCSS)
        primaryColor: stepFill, primaryBorderColor: step, primaryTextColor: fg, mainBkg: stepFill, nodeBorder: step,
        secondaryColor: dataFill, secondaryBorderColor: data, secondaryTextColor: fg,
        tertiaryColor: region, tertiaryBorderColor: rule, tertiaryTextColor: fg,
        lineColor: edge, defaultLinkColor: edge, textColor: fg, titleColor: fg,
        clusterBkg: region, clusterBorder: rule, edgeLabelBackground: panel,
        actorBkg: stepFill, actorBorder: step, actorTextColor: fg, actorLineColor: rule,
        signalColor: fg, signalTextColor: fg, labelBoxBkgColor: code, labelBoxBorderColor: rule, labelTextColor: fg,
        loopTextColor: muted, noteBkgColor: decFill, noteBorderColor: dec, noteTextColor: fg,
        activationBkgColor: dataFill, activationBorderColor: data, sequenceNumberColor: panel,
        // Mermaid's state labels default to stateBkg (the fill), which drew every state as an empty box.
        stateBkg: stepFill, stateBorder: step, stateLabelColor: fg, transitionColor: edge, transitionLabelColor: muted,
        compositeBackground: region, compositeTitleBackground: code, altBackground: region,
        xyChart: { backgroundColor: panel, titleColor: fg, xAxisLabelColor: muted, yAxisLabelColor: muted,
          xAxisTitleColor: muted, yAxisTitleColor: muted, xAxisLineColor: rule, yAxisLineColor: rule,
          xAxisTickColor: rule, yAxisTickColor: rule, plotColorPalette: [step, data, dec, edge].join(',') }
      },
      themeCSS: [
        '.node rect, .node .basic.label-container { rx: 7px; ry: 7px; }',
        '.node polygon { fill: ' + decFill + '; stroke: ' + dec + '; stroke-width: 1.25px; }',
        '.node path.label-container { fill: ' + dataFill + '; stroke: ' + data + '; stroke-width: 1.25px; }',
        '.nodeLabel, .nodeLabel p { line-height: 1.3; }',
        '.flowchart-link { stroke-width: 1.25px; }',
        '.marker, marker path { fill: ' + edge + ' !important; stroke: ' + edge + ' !important; }',
        '.edgeLabel, .edgeLabel p, .edgeLabel span { color: ' + muted + '; font-size: 12.5px; background: ' + panel + '; }',
        '.edgeLabel rect { fill: ' + panel + '; opacity: 1; }',
        '.cluster rect { rx: 10px; ry: 10px; stroke-width: 1px; }',
        '.cluster-label, .cluster-label span, .cluster-label p { color: ' + muted + ' !important; font-size: 12.5px; font-weight: 600; }',
        '.messageText { font-size: 15px !important; }',
        '.noteText, .noteText > tspan { font-size: 15px !important; }',
        'text.actor, text.actor > tspan { font-size: 15px !important; }',
        '.actor { stroke-width: 1.25px; }',
        'text.actor > tspan { font-weight: 600; }'
      ].join('\n')
    });
  }
  setup();

  var queue = Promise.resolve(), seq = 0;
  function draw(list) {
    list.forEach(function (n) {
      queue = queue.then(function () {
        if (n.getAttribute('data-processed') || n.classList.contains('err')) { return; }
        var id = 'gxd' + (++seq);
        return mermaid.render(id, withVocab(n.getAttribute('data-src'))).then(function (r) {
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
      return mermaid.parse(withVocab(n.getAttribute('data-src'))).then(function () { report.push({ id: id, ok: true }); },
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
