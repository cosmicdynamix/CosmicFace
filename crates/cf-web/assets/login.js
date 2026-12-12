// Login / password setup form. The form is submitted as a normal HTML form (not fetch)
// so the server can send the `Cookie` header back (fetch + Set-Cookie is unreliable).
(function () {
  "use strict";

  // ------------------------------------------------------------------ i18n
  // The language comes from `<html lang>` (the server reads the `cf_lang` cookie; default en).
  // I18N-DICT-START
  const I18N = {
    en: {
      "pw.short": "Password must be at least 8 characters",
      "pw.mismatch": "Passwords do not match",
      "user.rule": "Username: 3–32 characters; use lowercase letters, digits, . _ -",
    },
    tr: {
      "pw.short": "Şifre en az 8 karakter olmalı",
      "pw.mismatch": "Şifreler eşleşmiyor",
      "user.rule": "Kullanıcı adı 3–32 karakter; küçük harf, rakam, . _ - kullanın",
    },
  };
  // I18N-DICT-END

  const LANG = () => (document.documentElement.lang === "tr" ? "tr" : "en");

  /// t(key): simple translation; falls back to EN for a missing key.
  function t(key) {
    const dict = I18N[LANG()] || I18N.en;
    return dict[key] !== undefined ? dict[key] : I18N.en[key];
  }

  // EN / TR button: write the cookie (1 year, Path=/, SameSite=Lax), reload the page.
  const langBox = document.getElementById("lang-toggle");
  if (langBox) {
    langBox.addEventListener("click", (e) => {
      const b = e.target.closest("[data-lang]");
      if (!b) return;
      const cur = document.documentElement.lang === "tr" ? "tr" : "en";
      if (b.dataset.lang === cur) return;
      document.cookie = "cf_lang=" + b.dataset.lang + "; Path=/; Max-Age=31536000; SameSite=Lax";
      location.reload();
    });
  }

  // Theme button (the script in the head already set the initial value).
  const tbtn = document.getElementById("theme-toggle");
  if (tbtn) {
    tbtn.addEventListener("click", () => {
      const cur = document.documentElement.dataset.theme === "light" ? "light" : "dark";
      const next = cur === "light" ? "dark" : "light";
      document.documentElement.dataset.theme = next;
      try { localStorage.setItem("cf-theme", next); } catch {}
    });
  }
  const form = document.getElementById("login-form");
  if (!form) return;
  const user = document.getElementById("username");
  const pw = document.getElementById("password");
  const pw2 = document.getElementById("password2");
  const btn = form.querySelector("button[type=submit]");
  const err = document.getElementById("pw-err");
  const check = () => {
    const len = (pw.value || "").length;
    const match = !pw2 || pw2.value === pw.value;
    let msg = "";
    if (len && len < 8) msg = t("pw.short");
    else if (pw2 && pw2.value && !match) msg = t("pw.mismatch");
    if (!msg && user && form.action.endsWith("/setup")) {
      const u = (user.value || "").trim();
      if (u && !/^[a-z0-9._-]{3,32}$/.test(u)) msg = t("user.rule");
    }
    err.textContent = msg;
    btn.disabled = !!msg || (pw2 && pw2.value !== pw.value) || (!pw2 && len < 8);
  };
  user && user.addEventListener("input", check);
  pw.addEventListener("input", check);
  if (pw2) pw2.addEventListener("input", check);
  check();
})();