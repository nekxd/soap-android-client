/* ==========================================================================
   Soap Holo — лёгкий клиентский скрипт встроенной темы.
   --------------------------------------------------------------------------
   Скрипт намеренно маленький и без внешних зависимостей:
     • проставляет data-атрибуты для CSS;
     • реализует переход «на вкладку Поиск» → фокус в поле запроса;
     • аккуратно добавляет подсказки и «липкие» заголовки там, где это
       уместно на мобильном экране;
     • не вмешивается в логику самого сайта (чат, поиск, софт).
   ========================================================================== */
(function () {
  'use strict';

  var cfg = window.__SOAP_HOLO__ || {};
  var doc = document;

  function $(sel, root) {
    return (root || doc).querySelector(sel);
  }
  function $all(sel, root) {
    return Array.prototype.slice.call((root || doc).querySelectorAll(sel));
  }

  function page() {
    return doc.documentElement.getAttribute('data-sh-page') || cfg.page || '';
  }

  /* --- Поиск: фокус в поле ввода ------------------------------------- */
  function focusSearch(select) {
    var input =
      $('#menuWrap input.q') ||
      $('#menuWrap .brand_back input[type="text"]') ||
      $('#menuWrap input[name="q"]') ||
      $('.m-search-input') ||
      $('#hdrSearch input[type="text"]');
    if (!input) return false;
    try {
      input.focus({ preventScroll: false });
      if (select !== false && typeof input.select === 'function') {
        var len = (input.value || '').length;
        if (len > 0) input.setSelectionRange(0, len);
      }
    } catch (e) {
      try { input.focus(); } catch (e2) {}
    }
    return true;
  }
  window.SoapHoloFocusSearch = focusSearch;

  /* --- Главная: лёгкая полировка ------------------------------------- */
  function enhanceHome() {
    // На главной форма поиска отправляется на search.html?q=...
    // Ничего не перехватываем: пусть работает штатный обработчик сайта.
    var input = $('.m-search-input');
    if (input) {
      input.setAttribute('enterkeyhint', 'search');
      input.setAttribute('autocapitalize', 'off');
      input.setAttribute('autocorrect', 'off');
      input.setAttribute('spellcheck', 'false');
    }
  }

  /* --- Поиск: поиск по Enter и подсказки ------------------------------ */
  function enhanceSearch() {
    var input = $('#menuWrap input.q');
    if (input) {
      input.setAttribute('enterkeyhint', 'search');
      input.setAttribute('autocapitalize', 'off');
      input.setAttribute('autocorrect', 'off');
      input.setAttribute('spellcheck', 'false');
    }
    // Вкладки поиска на узком экране: прокручиваем активную вкладку в зону
    // видимости, чтобы она не пряталась за правым краем.
    var active = $('#allMarkTable td.current');
    var strip = $('#parentZaklId');
    if (active && strip) {
      try {
        var left = active.offsetLeft - 16;
        if (left > 0) strip.scrollLeft = Math.max(0, left);
      } catch (e) {}
    }
    // После динамической отрисовки результатов добавляем плавное появление.
    var results = $('#results');
    if (results && 'MutationObserver' in window) {
      var first = true;
      var obs = new MutationObserver(function () {
        if (first) { first = false; return; }
        $all('.res', results).forEach(function (el, i) {
          if (!el.style.animationDelay) {
            el.style.animationDelay = Math.min(i, 8) * 18 + 'ms';
          }
        });
      });
      obs.observe(results, { childList: true });
    }
  }

  /* --- Чат: удобства ввода -------------------------------------------- */
  function enhanceChat() {
    var text = $('#chatText');
    if (text) {
      text.setAttribute('enterkeyhint', 'send');
      text.setAttribute('autocapitalize', 'sentences');
      text.setAttribute('autocorrect', 'off');
    }
    var nick = $('#nickInput');
    if (nick) {
      nick.setAttribute('autocapitalize', 'off');
      nick.setAttribute('autocorrect', 'off');
      nick.setAttribute('spellcheck', 'false');
    }
    // Прокручиваем окно чата вниз после подгрузки истории.
    var log = $('#log');
    if (log) {
      var stick = function () {
        if (log.scrollHeight - log.scrollTop - log.clientHeight < 80) {
          log.scrollTop = log.scrollHeight;
        }
      };
      setTimeout(function () { log.scrollTop = log.scrollHeight; }, 250);
      if ('MutationObserver' in window) {
        new MutationObserver(stick).observe(log, { childList: true, subtree: true });
      }
    }
    var compose = $('.compose');
    if (compose) {
      compose.addEventListener('focusin', function (e) {
        var t = e.target;
        if (t && (t.id === 'chatText' || t.id === 'nickInput')) {
          setTimeout(function () {
            try { t.scrollIntoView({ block: 'nearest', behavior: 'smooth' }); } catch (err) {}
          }, 220);
        }
      });
    }
  }

  /* --- Софт: поиск по Enter и скачивание прямо в приложении ----------- */
  function closestAnchor(el, root, cls) {
    while (el && el !== root) {
      if (el.tagName === 'A' && (' ' + (el.className || '') + ' ').indexOf(' ' + cls + ' ') >= 0) {
        return el;
      }
      el = el.parentNode;
    }
    return null;
  }
  function cardTitle(a) {
    var n = a;
    while (n && n !== doc) {
      if ((' ' + (n.className || '') + ' ').indexOf(' appCard ') >= 0) {
        var t = n.querySelector ? n.querySelector('.appTitle') : null;
        if (t) return (t.textContent || t.innerText || '').replace(/^\s+|\s+$/g, '');
      }
      n = n.parentNode;
    }
    return '';
  }
  function enhanceSoft() {
    var input = $('#hdrSearch input[type="text"]');
    if (input) {
      input.setAttribute('enterkeyhint', 'search');
      input.setAttribute('autocapitalize', 'off');
      input.setAttribute('autocorrect', 'off');
      input.setAttribute('spellcheck', 'false');
    }
    $all('#softResults .appCard').forEach(function (card, i) {
      card.style.animationDelay = Math.min(i, 10) * 22 + 'ms';
    });
    // Перехватываем клик по «Скачать»: загрузку выполняет Rust-ядро (TLS,
    // редиректы, прогресс), а не старый WebView/браузер.
    var results = $('#softResults');
    if (results && !results.getAttribute('data-sh-dl')) {
      results.setAttribute('data-sh-dl', '1');
      results.addEventListener('click', function (e) {
        var target = e.target || e.srcElement;
        var a = closestAnchor(target, results, 'dl');
        if (!a) return;
        var href = a.getAttribute('href') || '';
        if (!href || href === '#' || href.indexOf('javascript:') === 0) return;
        if (window.SoapHolo && typeof window.SoapHolo.download === 'function') {
          var abs = a.href || href;
          if (e.preventDefault) e.preventDefault(); else e.returnValue = false;
          if (e.stopPropagation) e.stopPropagation();
          try {
            window.SoapHolo.download(abs, cardTitle(a), location.href);
          } catch (err) {}
          return false;
        }
      }, true);
    }
  }

  /* --- Общее ---------------------------------------------------------- */
  // classList в WebKit Android 2.3 отсутствует, поэтому работаем с className.
  function addClass(el, name) {
    var cur = ' ' + (el.className || '') + ' ';
    if (cur.indexOf(' ' + name + ' ') < 0) {
      el.className = (el.className ? el.className + ' ' : '') + name;
    }
  }
  function setViewportHints() {
    var de = doc.documentElement;
    addClass(de, 'soap-holo');
    addClass(de, 'soap-holo-ready');
  }

  function run() {
    setViewportHints();
    switch (page()) {
      case 'home':
        enhanceHome();
        break;
      case 'search':
        enhanceSearch();
        break;
      case 'chat':
        enhanceChat();
        break;
      case 'soft':
        enhanceSoft();
        break;
      default:
        break;
    }
    // Если страница поиска открыта без запроса — сразу ставим курсор в поле.
    if (page() === 'search' && !/[?&]q=/.test(location.search)) {
      setTimeout(function () { focusSearch(false); }, 60);
    }
  }

  if (doc.readyState === 'loading') {
    doc.addEventListener('DOMContentLoaded', run);
  } else {
    run();
  }

  // SPA-подобных переходов у сайта нет, но на всякий случай поддерживаем
  // повторный вызов инициализации из Java-хоста.
  window.SoapHoloRefresh = run;
})();
