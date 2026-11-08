// Sprache merken + Screenshot-Betrachter
(function () {
  document.querySelectorAll('[data-lang]').forEach(function (a) {
    a.addEventListener('click', function () {
      try { localStorage.setItem('speedypdf-lang', a.getAttribute('data-lang')); } catch (e) {}
    });
  });
  document.querySelectorAll('.viewer').forEach(function (v) {
    var main = v.querySelector('.stage img');
    var buttons = v.querySelectorAll('.thumbs button');
    buttons.forEach(function (b) {
      b.addEventListener('click', function () {
        main.src = b.getAttribute('data-src');
        main.alt = b.getAttribute('data-alt');
        buttons.forEach(function (o) { o.setAttribute('aria-pressed', o === b ? 'true' : 'false'); });
      });
    });
  });
})();
