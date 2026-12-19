// CosmicFace dashboard client (vanilla JS, no dependencies).
//
// Pages arrive on the server as skeletons only; content is drawn from the JSON API and
// updated live via `/dash/events` (SSE). All external data is escaped with `esc()`.

(function () {
  "use strict";

  // ------------------------------------------------------------------ helpers

  const $ = (sel, root) => (root || document).querySelector(sel);
  const $$ = (sel, root) => Array.from((root || document).querySelectorAll(sel));
  const page = document.body.dataset.page;

  // ------------------------------------------------------------------ i18n
  // The language comes from `<html lang>` (the server reads the `cf_lang` cookie; default en).
  // The EN/TR button writes the cookie and reloads the page (initLangToggle below).
  // I18N-DICT-START
  const I18N = {
    en: {
      "net.timeout": "request timed out",
      "net.unreachable": "could not reach the server",
      "net.session": "session required",
      "common.copied": "Copied",
      "common.copy": "Copy",
      "common.close": "Close",
      "common.save": "Save",
      "common.delete": "Delete",
      "common.error": "Error",
      "common.all": "All",
      "common.examples": "Examples",
      "common.files": "files",
      "common.selectedFiles": "files selected",
      "common.perSec": "s",
      "stat.speed": "↓ {speed}/{unit}",
      "eta.sec": "{n} s",
      "eta.min": "{n} min",
      "eta.hour": "{n} h",
      "status.queued": "Queued",
      "status.running": "Downloading",
      "status.paused": "Paused",
      "status.done": "Done",
      "status.failed": "Failed",
      "status.cancelled": "Cancelled",
      "job.cancel": "Cancel",
      "job.retry": "Retry",
      "job.failedToast": "Download failed: {path}",
      "job.cancelled": "Download cancelled",
      "job.requeued": "Back in the queue",
      "err.prefix": "Error: {msg}",
      "conn.on": "Live connection open",
      "conn.off": "Connection lost, retrying…",
      "prune.working": "Cleaning up…",
      "prune.done": "{n} files deleted, {size} freed",
      "prune.err": "Cleanup error: {msg}",
      "prune.btn": "Delete orphaned files",
      "prune.confirm": "Files not used by any version will be permanently deleted. Continue?",
      "upd.toast": "Updates available for {n} models: {names}{more}",
      "upd.notif": "CosmicFace: updates available",
      "upd.checking": "Checking…",
      "upd.found": "Updates in {n} repos",
      "upd.none": "All repos are up to date",
      "upd.err": "Check error: {msg}",
      "upd.checkBtn": "Check updates",
      "me.admin": "admin",
      "recent.empty": "No downloads yet. Paste an HF link above.",
      "repo.downloading": "downloading",
      "repo.updateTip": "New version on Hugging Face",
      "repo.update": "update",
      "repo.pinnedTip": "Pinned",
      "repo.pinned": "pinned",
      "repo.hiddenTip": "Hidden from clients",
      "repo.hidden": "hidden",
      "repo.noMatch": "No matching repos.",
      "repo.libraryEmpty": "Library is empty.",
      "repo.clearFilters": "Try clearing the filters.",
      "repo.pasteLink": "Paste an HF link above.",
      "repo.onDisk": "on disk",
      "repo.downloadedAt": "Downloaded {date}",
      "repo.inRepo": "{n} files in repo",
      "repo.inRepo.one": "1 file in repo",
      "models.count": "{n} models",
      "models.makerMeta": "{n} models · {size}",
      "models.count.one": "{n} model",
      "models.makerMeta.one": "{n} model · {size}",
      "upd.toast.one": "Update available for 1 model: {names}{more}",
      "models.prev": "← Previous",
      "models.next": "Next →",
      "makers.empty": "No models yet — add one above.",
      "data.err": "Could not load data: {msg}",
      "preview.gatedTip": "Requires an HF token from Settings",
      "preview.fileCount": "{n} files · {size}",
      "preview.quantHint": "Select a quant (more than one is possible):",
      "preview.filterPh": "Filter files: *.safetensors, Q4_K_M, tokenizer…",
      "preview.selectVisible": "Select visible",
      "preview.clear": "Clear",
      "preview.enqueue": "Add to queue",
      "preview.enqueueN": "Add to queue ({n})",
      "preview.adding": "Adding…",
      "preview.added": "{n} files added to the queue{skipped}",
      "preview.skipped": " ({n} already queued)",
      "preview.addErr": "Could not add: {msg}",
      "preview.stored": "stored",
      "preview.noFilesMatch": "No files match the filter.",
      "preview.warnSpace": "· free space may not be enough ({size})",
      "preview.pickFiles": "Select the files to download",
      "preview.previewing": "Previewing…",
      "preview.fetching": "Fetching info from Hugging Face…",
      "preview.previewBtn": "Preview",
      "detail.newVersion": "New version: {rev}",
      "detail.upToDate": "Up to date",
      "detail.applying": "Adding to queue…",
      "detail.queuedForUpdate": "{n} files queued for the update (the old version is kept)",
      "detail.alreadyUpToDate": "Already up to date",
      "detail.updateErr": "Update error: {msg}",
      "detail.updateBtn": "Update",
      "detail.confirmDeleteFiles": "Delete {n} files? (they are removed from all versions)",
      "detail.filesDeleted": "{n} files deleted, {size} freed",
      "detail.deleteErr": "Delete error: {msg}",
      "detail.confirmRepoName": "Type the repo name to confirm: {name}",
      "detail.confirmDeleteRepo": "Delete {repo} entirely? This cannot be undone.",
      "detail.repoDeleted": "Repo deleted, {size} freed",
      "detail.confirmDeleteVersion": "Delete this version? {rev}",
      "detail.versionDeleted": "Version deleted, {size} freed",
      "detail.saved": "Saved",
      "detail.saveErr": "Save error: {msg}",
      "detail.deleteSelected": "Delete selected",
      "detail.storedOf": "{stored}/{total} files stored",
      "detail.updateAvailable": "update available",
      "detail.statStored": "Stored",
      "detail.statFiles": "{stored} / {total} files",
      "detail.statTotalSize": "Total size",
      "detail.statActiveVersion": "Active version",
      "detail.versions": "Downloaded versions",
      "detail.tabFiles": "Files ({n})",
      "detail.tabVersions": "Versions ({n})",
      "detail.tabEdit": "Edit",
      "detail.tabDelete": "Delete",
      "detail.badgeMissing": "missing",
      "detail.noFiles": "No files",
      "detail.addMissing": "Add missing files…",
      "detail.versionActive": "active",
      "detail.activeVersionNote": "The active version cannot be deleted",
      "detail.versionsNote": "Old versions (clients like Strata request a model with the full version code) are not deleted automatically; delete them manually here.",
      "detail.thVersion": "Version",
      "detail.thFiles": "Files",
      "detail.thSize": "Size",
      "detail.thDate": "Date",
      "detail.noVersions": "No versions stored",
      "detail.notesLabel": "Notes",
      "detail.notesPh": "e.g. good for code models, 32K context",
      "detail.tagsLabel": "Tags (comma-separated)",
      "detail.tagsPh": "code, favorite, strata",
      "detail.ollamaLabel": "Ollama short name",
      "detail.ollamaPh": "e.g. inkling → ollama pull {host}/inkling:IQ3_S",
      "detail.pin": "Pin",
      "detail.pinHelp": "— cannot be deleted or updated",
      "detail.hide": "Hide",
      "detail.hideHelp": "— invisible to clients",
      "detail.updateNote": "New versions are not downloaded automatically; the dashboard only shows an \"update available\" warning — you start the download.",
      "detail.deleteRepo": "Delete repo",
      "detail.deleteRepoNote": "All files, versions and the record are deleted. Files shared with other repos are kept.",
      "detail.confirmPh": "confirm: {repo}",
      "detail.deleteForever": "Delete permanently",
      "detail.sectionUpdate": "Update",
      "detail.checkOnHf": "Check on HF",
      "detail.newVersionBadge": "new version available",
      "detail.onlyChangedNote": "Only changed files are downloaded; the old version is kept.",
      "detail.sectionUsage": "Usage",
      "queue.empty": "Queue is empty.",
      "queue.filterEmpty": "No jobs in this filter.",
      "queue.summary": "{running} downloading · {queued} queued · total {speed}/{unit} · {left} left",
      "queue.none": "No active downloads.",
      "queue.err": "Could not load the queue: {msg}",
      "queue.cancelAll": "Cancel all",
      "queue.retryFailed": "Retry failed",
      "queue.failedBadge": "Failed ({n})",
      "queue.showMore": "Show {n} more",
      "queue.groupRate": "↓ {speed}/{unit} · {eta}",
      "settings.snippetHf": "# Hugging Face clients (huggingface_hub, transformers, Unsloth, Strata…)",
      "settings.snippetOllama": "# Ollama (GGUF)",
      "settings.testing": "Testing…",
      "settings.accessible": "Accessible: {path}",
      "settings.savedRestart": "saved — restart the server",
      "settings.permanentMount": "For a permanent mount (root):",
      "settings.savedTakesEffect": "Saved — takes effect after a restart",
      "settings.pwShort": "New password must be at least 8 characters",
      "settings.pwMismatch": "Passwords do not match",
      "settings.pwChanged": "Your password has been changed",
      "tokens.noExpiry": "no expiry",
      "tokens.neverUsed": "never used",
      "tokens.revoked": "revoked",
      "tokens.revoke": "Revoke",
      "tokens.empty": "No tokens yet — give one a name above and create it.",
      "tokens.onceNote": "This token is never shown again. In your client:",
      "tokens.ollamaComment": "# ollama: with the Authorization header",
      "tokens.revokeConfirm": "Revoke this token? Clients using it will lose access.",
      "tokens.revokedToast": "Token revoked",
      "tokens.revokeErr": "Revoke error: {msg}",
      "users.user": "user",
      "users.disabled": "disabled",
      "users.created": "created: {date}",
      "users.resetPass": "Reset password",
      "users.takeAway": "Remove admin",
      "users.makeAdmin": "Make admin",
      "users.enable": "Enable",
      "users.disable": "Disable",
      "users.empty": "No users yet — add an account above.",
      "users.added": "User added",
      "users.pwPrompt": "New password (at least 8 characters):",
      "users.pwReset": "Password reset",
      "users.roleUpdated": "Role updated",
      "users.statusUpdated": "Account status updated",
      "users.deleteConfirm": "Delete this user and all their tokens?",
      "users.deleted": "User deleted",
      "access.off": "Client access is open (anyone on the network can download).",
      "access.lan": "LAN is open; clients from the internet must send a token.",
      "access.all": "Clients must now always send a token.",
      "notify.none": "No browser notifications",
      "notify.on": "Notifications: on",
      "notify.blocked": "Notifications: blocked",
      "notify.ask": "Allow notifications",
    },
    tr: {
      "net.timeout": "istek zaman aşımına uğradı",
      "net.unreachable": "sunucuya ulaşılamadı",
      "net.session": "oturum gerekli",
      "common.copied": "Kopyalandı",
      "common.copy": "Kopyala",
      "common.close": "Kapat",
      "common.save": "Kaydet",
      "common.delete": "Sil",
      "common.error": "Hata",
      "common.all": "Tümü",
      "common.examples": "Örnek",
      "common.files": "dosya",
      "common.selectedFiles": "dosya seçili",
      "common.perSec": "sn",
      "stat.speed": "↓ {speed}/{unit}",
      "eta.sec": "{n} sn",
      "eta.min": "{n} dk",
      "eta.hour": "{n} sa",
      "status.queued": "sırada",
      "status.running": "iniyor",
      "status.paused": "duraklatıldı",
      "status.done": "tamam",
      "status.failed": "hata",
      "status.cancelled": "iptal",
      "job.cancel": "İptal",
      "job.retry": "Yeniden dene",
      "job.failedToast": "İndirme başarısız: {path}",
      "job.cancelled": "İndirme iptal edildi",
      "job.requeued": "Yeniden kuyruğa alındı",
      "err.prefix": "Hata: {msg}",
      "conn.on": "Canlı bağlantı açık",
      "conn.off": "Bağlantı koptu, yeniden deneniyor…",
      "prune.working": "Temizleniyor…",
      "prune.done": "{n} dosya silindi, {size} boşaldı",
      "prune.err": "Temizlik hatası: {msg}",
      "prune.btn": "Sahipsiz dosyaları temizle",
      "prune.confirm": "Hiçbir sürümün kullanmadığı dosyalar kalıcı olarak silinecek. Devam edilsin mi?",
      "upd.toast": "{n} model için güncelleme var: {names}{more}",
      "upd.notif": "CosmicFace: güncelleme var",
      "upd.checking": "Denetleniyor…",
      "upd.found": "{n} repoda güncelleme var",
      "upd.none": "Tüm depolar güncel",
      "upd.err": "Denetim hatası: {msg}",
      "upd.checkBtn": "Güncellemeleri denetle",
      "me.admin": "yönetici",
      "recent.empty": "Henüz indirme yok. Yukarıdan bir HF linki yapıştır.",
      "repo.downloading": "indiriliyor",
      "repo.updateTip": "Hugging Face'te yeni sürüm var",
      "repo.update": "güncelleme",
      "repo.pinnedTip": "Sabitlenmiş",
      "repo.pinned": "sabit",
      "repo.hiddenTip": "İstemcilere gizli",
      "repo.hidden": "gizli",
      "repo.noMatch": "Eşleşen repo yok.",
      "repo.libraryEmpty": "Kütüphane henüz boş.",
      "repo.clearFilters": "Filtreleri temizlemeyi dene.",
      "repo.pasteLink": "Yukarıdan bir HF linki yapıştırın.",
      "repo.onDisk": "diskte",
      "repo.downloadedAt": "İndirildi: {date}",
      "repo.inRepo": "depoda {n} dosya",
      "repo.inRepo.one": "depoda 1 dosya",
      "models.count": "{n} model",
      "models.makerMeta": "{n} model · {size}",
      "models.count.one": "{n} model",
      "models.makerMeta.one": "{n} model · {size}",
      "upd.toast.one": "1 model için güncelleme var: {names}{more}",
      "models.prev": "← Önceki",
      "models.next": "Sonraki →",
      "makers.empty": "Henüz model yok — yukarıdan ekleyin.",
      "data.err": "Veri alınamadı: {msg}",
      "preview.gatedTip": "Ayarlar'dan HF token gerekir",
      "preview.fileCount": "{n} dosya · {size}",
      "preview.quantHint": "Quant seç (birden fazla olabilir):",
      "preview.filterPh": "Dosya filtrele: *.safetensors, Q4_K_M, tokenizer…",
      "preview.selectVisible": "Görünenleri seç",
      "preview.clear": "Temizle",
      "preview.enqueue": "Kuyruğa ekle",
      "preview.enqueueN": "Kuyruğa ekle ({n})",
      "preview.adding": "Ekleniyor…",
      "preview.added": "{n} dosya kuyruğa eklendi{skipped}",
      "preview.skipped": " ({n} zaten sırada)",
      "preview.addErr": "Eklenemedi: {msg}",
      "preview.stored": "depoda",
      "preview.noFilesMatch": "Filtreye uyan dosya yok.",
      "preview.warnSpace": "· boş alan yetmeyebilir ({size})",
      "preview.pickFiles": "İndirilecek dosya seçin",
      "preview.previewing": "Önizleniyor…",
      "preview.fetching": "Hugging Face'ten bilgi alınıyor…",
      "preview.previewBtn": "Önizle",
      "detail.newVersion": "Yeni sürüm var: {rev}",
      "detail.upToDate": "Güncel",
      "detail.applying": "Kuyruğa ekleniyor…",
      "detail.queuedForUpdate": "{n} dosya güncelleme için kuyruğa eklendi (eski sürüm saklanıyor)",
      "detail.alreadyUpToDate": "Zaten güncel",
      "detail.updateErr": "Güncelleme hatası: {msg}",
      "detail.updateBtn": "Güncelle",
      "detail.confirmDeleteFiles": "{n} dosya silinsin mi? (tüm sürümlerden çıkarılır)",
      "detail.filesDeleted": "{n} dosya silindi, {size} boşaldı",
      "detail.deleteErr": "Silme hatası: {msg}",
      "detail.confirmRepoName": "Onay için repo adını yazın: {name}",
      "detail.confirmDeleteRepo": "{repo} tamamen silinsin mi? Bu işlem geri alınamaz.",
      "detail.repoDeleted": "Repo silindi, {size} boşaldı",
      "detail.confirmDeleteVersion": "Bu sürüm silinsin mi? {rev}",
      "detail.versionDeleted": "Sürüm silindi, {size} boşaldı",
      "detail.saved": "Kaydedildi",
      "detail.saveErr": "Kayıt hatası: {msg}",
      "detail.deleteSelected": "Seçilenleri sil",
      "detail.storedOf": "{stored}/{total} dosya depoda",
      "detail.updateAvailable": "güncelleme var",
      "detail.statStored": "Depoda",
      "detail.statFiles": "{stored} / {total} dosya",
      "detail.statTotalSize": "Toplam boyut",
      "detail.statActiveVersion": "Etkin sürüm",
      "detail.versions": "İndirilen sürümler",
      "detail.tabFiles": "Dosyalar ({n})",
      "detail.tabVersions": "Sürümler ({n})",
      "detail.tabEdit": "Düzenle",
      "detail.tabDelete": "Sil",
      "detail.badgeMissing": "yok",
      "detail.noFiles": "Dosya yok",
      "detail.addMissing": "Eksik dosyaları ekle…",
      "detail.versionActive": "etkin",
      "detail.activeVersionNote": "etkin sürüm silinemez",
      "detail.versionsNote": "Eski sürümler (Strata gibi istemciler tam sürüm koduyla model ister) otomatik silinmez; yalnız buradan elle silinir.",
      "detail.thVersion": "Sürüm",
      "detail.thFiles": "Dosya",
      "detail.thSize": "Boyut",
      "detail.thDate": "Tarih",
      "detail.noVersions": "Depoda sürüm yok",
      "detail.notesLabel": "Not",
      "detail.notesPh": "ör. kod modelleri için iyi, 32K bağlam",
      "detail.tagsLabel": "Etiketler (virgülle)",
      "detail.tagsPh": "kod, favori, strata",
      "detail.ollamaLabel": "Ollama kısa adı",
      "detail.ollamaPh": "ör. inkling → ollama pull {host}/inkling:IQ3_S",
      "detail.pin": "Sabitle",
      "detail.pinHelp": "— silinemez, güncellenmez",
      "detail.hide": "Gizle",
      "detail.hideHelp": "— istemcilere görünmez",
      "detail.updateNote": "Yeni sürümler kendiliğinden indirilmez; dashboard yalnız \"güncelleme var\" uyarısı gösterir, indirmeyi sen başlatırsın.",
      "detail.deleteRepo": "Repoyu sil",
      "detail.deleteRepoNote": "Tüm dosyalar, sürümler ve kayıt silinir. Başka repolarla paylaşılan dosyalar korunur.",
      "detail.confirmPh": "onay: {repo}",
      "detail.deleteForever": "Kalıcı sil",
      "detail.sectionUpdate": "Güncelleme",
      "detail.checkOnHf": "HF'te denetle",
      "detail.newVersionBadge": "yeni sürüm var",
      "detail.onlyChangedNote": "Yalnız değişen dosyalar indirilir; eski sürüm saklanır.",
      "detail.sectionUsage": "Kullanım",
      "queue.empty": "Kuyruk boş.",
      "queue.filterEmpty": "Bu filtrede iş yok.",
      "queue.summary": "{running} iniyor · {queued} sırada · toplam {speed}/{unit} · kalan {left}",
      "queue.none": "Etkin indirme yok.",
      "queue.err": "Kuyruk alınamadı: {msg}",
      "queue.cancelAll": "Tümünü iptal et",
      "queue.retryFailed": "Hatalıları yeniden dene",
      "queue.failedBadge": "Hata ({n})",
      "queue.showMore": "{n} dosya daha göster",
      "queue.groupRate": "↓ {speed}/{unit} · {eta}",
      "settings.snippetHf": "# Hugging Face istemcileri (huggingface_hub, transformers, Unsloth, Strata…)",
      "settings.snippetOllama": "# Ollama (GGUF)",
      "settings.testing": "Deneniyor…",
      "settings.accessible": "Erişilebilir: {path}",
      "settings.savedRestart": "kaydedildi — sunucuyu yeniden başlatın",
      "settings.permanentMount": "Kalıcı bağlama için (root):",
      "settings.savedTakesEffect": "Kaydedildi — yeniden başlatınca etkinleşir",
      "settings.pwShort": "Yeni şifre en az 8 karakter olmalı",
      "settings.pwMismatch": "Şifreler eşleşmiyor",
      "settings.pwChanged": "Şifreniz değiştirildi",
      "tokens.noExpiry": "süresiz",
      "tokens.neverUsed": "hiç kullanılmadı",
      "tokens.revoked": "iptal edildi",
      "tokens.revoke": "İptal et",
      "tokens.empty": "Henüz token yok — yukarıdan bir ad verip üretin.",
      "tokens.onceNote": "Bu token bir daha gösterilmez. İstemcide:",
      "tokens.ollamaComment": "# ollama: Authorization başlığı ile",
      "tokens.revokeConfirm": "Bu token iptal edilsin mi? Onu kullanan istemciler erişemez.",
      "tokens.revokedToast": "Token iptal edildi",
      "tokens.revokeErr": "İptal hatası: {msg}",
      "users.user": "kullanıcı",
      "users.disabled": "kapalı",
      "users.created": "oluşturma: {date}",
      "users.resetPass": "Şifre sıfırla",
      "users.takeAway": "Yetkiyi al",
      "users.makeAdmin": "Yönetici yap",
      "users.enable": "Etkinleştir",
      "users.disable": "Kapat",
      "users.empty": "Henüz kullanıcı yok — yukarıdan hesap ekleyin.",
      "users.added": "Kullanıcı eklendi",
      "users.pwPrompt": "Yeni şifre (en az 8 karakter):",
      "users.pwReset": "Şifre sıfırlandı",
      "users.roleUpdated": "Rol güncellendi",
      "users.statusUpdated": "Hesap durumu güncellendi",
      "users.deleteConfirm": "Bu kullanıcı ve tüm tokenları silinsin mi?",
      "users.deleted": "Kullanıcı silindi",
      "access.off": "İstemci erişimi açık (ağdaki herkes indirebilir).",
      "access.lan": "LAN serbest; internetten gelenler token göndermek zorunda.",
      "access.all": "İstemciler artık her zaman token göndermek zorunda.",
      "notify.none": "Tarayıcı bildirimi yok",
      "notify.on": "Bildirim: açık",
      "notify.blocked": "Bildirim: engelli",
      "notify.ask": "Bildirimlere izin ver",
    },
  };
  // I18N-DICT-END

  const LANG = () => (document.documentElement.lang === "tr" ? "tr" : "en");
  const LOCALE = () => (LANG() === "tr" ? "tr-TR" : "en-US");

  /// t(key, vars): simple {name} substitution; falls back to EN for a missing key.
  function t(key, vars) {
    const dict = I18N[LANG()] || I18N.en;
    // Singular form: when n === 1, use "<key>.one" if it exists (avoid "1 models").
    if (vars && vars.n === 1 && (dict[key + ".one"] !== undefined || I18N.en[key + ".one"] !== undefined)) key += ".one";
    let s = dict[key] !== undefined ? dict[key] : I18N.en[key];
    if (s === undefined) return key;
    if (vars) for (const k in vars) s = s.split("{" + k + "}").join(vars[k]);
    return s;
  }

  // EN / TR button: write the cookie (1 year, Path=/, SameSite=Lax), reload the page.
  (function initLangToggle() {
    const box = document.getElementById("lang-toggle");
    if (!box) return;
    box.addEventListener("click", (e) => {
      const b = e.target.closest("[data-lang]");
      if (!b) return;
      const cur = document.documentElement.lang === "tr" ? "tr" : "en";
      if (b.dataset.lang === cur) return;
      document.cookie = "cf_lang=" + b.dataset.lang + "; Path=/; Max-Age=31536000; SameSite=Lax";
      location.reload();
    });
  })();

  // Theme: the script in the head sets the initial value; the button here only toggles.
  (function initTheme() {
    const btn = $("#theme-toggle");
    if (!btn) return;
    btn.addEventListener("click", () => {
      const cur = document.documentElement.dataset.theme === "light" ? "light" : "dark";
      const next = cur === "light" ? "dark" : "light";
      document.documentElement.dataset.theme = next;
      try { localStorage.setItem("cf-theme", next); } catch {}
    });
  })();

  function esc(s) {
    return String(s ?? "").replace(/[&<>"']/g, (c) => ({
      "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;",
    }[c]));
  }

  function humanSize(b) {
    if (b == null || isNaN(b)) return "—";
    const u = ["B", "KiB", "MiB", "GiB", "TiB"];
    let v = Number(b), i = 0;
    while (v >= 1024 && i < u.length - 1) { v /= 1024; i++; }
    return (i === 0 ? v : v.toFixed(v >= 100 ? 0 : v >= 10 ? 1 : 2)) + " " + u[i];
  }

  function fmtEta(sec) {
    if (sec == null || !isFinite(sec) || sec < 0) return "";
    sec = Math.round(sec);
    if (sec < 60) return t("eta.sec", { n: sec });
    if (sec < 3600) return t("eta.min", { n: Math.floor(sec / 60) }) + " " + t("eta.sec", { n: sec % 60 });
    return t("eta.hour", { n: Math.floor(sec / 3600) }) + " " + t("eta.min", { n: Math.floor((sec % 3600) / 60) });
  }

  function pct(done, total) {
    return total > 0 ? Math.min(100, (done / total) * 100) : 0;
  }

  async function api(path, opts) {
    const ctl = new AbortController();
    const timer = setTimeout(() => ctl.abort(), 60000);
    let res;
    try {
      res = await fetch(path, { ...opts, signal: ctl.signal });
    } catch (e) {
      throw new Error(e.name === "AbortError" ? t("net.timeout") : t("net.unreachable"));
    } finally {
      clearTimeout(timer);
    }
    if (res.status === 401) {
      // Session dropped (expired, password changed, or account disabled).
      location.href = "/login?next=" + encodeURIComponent(location.pathname + location.search);
      throw new Error(t("net.session"));
    }
    if (!res.ok) {
      let msg = res.status + " " + res.statusText;
      try { msg = (await res.json()).error || msg; } catch {}
      throw new Error(msg);
    }
    return res.json();
  }

  const postJSON = (path, body) => api(path, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body ?? {}),
  });

  function toast(msg, kind) {
    const box = $("#toasts");
    if (!box) return;
    const el = document.createElement("div");
    el.className = "toast " + (kind || "");
    el.textContent = msg;
    box.appendChild(el);
    setTimeout(() => el.remove(), kind === "err" ? 7000 : 3500);
  }

  /// Org → display-name mapping (DESIGN.md catalog structure). The SINGLE place: the home
  /// grid, the maker page title and the org line on cards all use it.
  /// Unknown orgs are shown as-is. Matching is case-insensitive.
  const MAKER_NAMES = {
    google: "Google",
    openai: "OpenAI",
    "deepseek-ai": "DeepSeek",
    qwen: "Alibaba · Qwen",
    "meta-llama": "Meta",
    mistralai: "Mistral AI",
    nvidia: "NVIDIA",
    microsoft: "Microsoft",
    thinkingmachines: "Thinking Machines",
    unsloth: "Unsloth",
    "ibm-granite": "IBM",
    huggingfacetb: "Hugging Face",
    nanbeige: "Nanbeige",
  };
  const makerName = (org) => MAKER_NAMES[String(org || "").toLowerCase()] || org;

  function debounce(fn, ms) {
    let t;
    return (...a) => { clearTimeout(t); t = setTimeout(() => fn(...a), ms); };
  }

  /// Loading skeleton: pulsing blocks row by row (CSS: .skel).
  function skeletonRows(n, widths) {
    let h = `<div class="skel-rows" aria-hidden="true">`;
    for (let i = 0; i < n; i++) {
      const w = (widths && widths[i % widths.length]) || (70 - i * 7);
      h += `<div class="skel-row"><div class="skel" style="height:12px;width:${w}%"></div></div>`;
    }
    return h + `</div>`;
  }

  async function copyText(text) {
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      // No Clipboard API under http:// (insecure context): fall back to the old method.
      const ta = document.createElement("textarea");
      ta.value = text;
      ta.style.position = "fixed";
      ta.style.opacity = "0";
      document.body.appendChild(ta);
      ta.select();
      try { document.execCommand("copy"); } catch {}
      ta.remove();
    }
    toast(t("common.copied"), "ok");
  }

  function snippet(text) {
    return `<div class="snippet-wrap"><pre class="snippet">${esc(text)}</pre>` +
      `<button class="btn small copy" data-action="copy" data-text="${esc(text)}">${esc(t("common.copy"))}</button></div>`;
  }

  const ORIGIN = location.origin;

  // ------------------------------------------------------------------ job status

  /// Known status keys; unknown ones show the raw value (old behavior).
  const statusLabel = (s) => (I18N.en["status." + s] !== undefined ? t("status." + s) : s);
  const isActive = (s) => s === "queued" || s === "running" || s === "paused";

  const jobs = new Map(); // id → job

  /// `hideRepo`: inside a queue group the repo name is already in the group header,
  /// so the meta line drops it (the status badge stays).
  function jobHTML(j, compact, hideRepo) {
    const total = j.size || 0;
    const p = j.status === "done" ? 100 : pct(j.downloaded, total);
    const repo = String(j.repo_id || "").replace(/^(model|dataset)\//, "");
    const barCls = j.status === "done" ? "done" : j.status === "failed" ? "failed" : "";
    let action = "";
    if (isActive(j.status)) {
      action = `<button class="btn small ghost danger" data-action="cancel-job" data-id="${esc(j.id)}">${esc(t("job.cancel"))}</button>`;
    } else if (j.status === "failed" || j.status === "cancelled") {
      action = `<button class="btn small" data-action="retry-job" data-id="${esc(j.id)}">${esc(t("job.retry"))}</button>`;
    }
    const rate = j.status === "running" && j.speed_bps > 0
      ? `${humanSize(j.speed_bps)}/${t("common.perSec")}<br><span class="muted">${fmtEta(j.eta_secs)}</span>`
      : "";
    return `<div class="job" data-job="${esc(j.id)}">
  <div class="job-file">
    <code title="${esc(j.path)}">${esc(j.path)}</code>
    <div class="job-meta">${hideRepo ? "" : `${esc(repo)} · `}<span class="badge ${esc(j.status)}">${esc(statusLabel(j.status))}</span></div>
    ${j.status === "failed" && j.error ? `<div class="job-error">${esc(j.error)}</div>` : ""}
  </div>
  <div class="job-prog">
    <div class="job-prog-text"><span class="jp-bytes">${humanSize(j.status === "done" ? total : j.downloaded)} / ${humanSize(total)}</span><span class="jp-pct">${p.toFixed(0)}%</span></div>
    <div class="progress"><div class="bar ${barCls}" style="width:${p.toFixed(1)}%"></div></div>
  </div>
  ${compact ? "" : `<div class="job-rate">${rate}</div>`}
  <div class="job-actions">${action}</div>
</div>`;
  }

  /// SSE progress events: the model updates immediately, DOM writes are
  /// batched into one pass with requestAnimationFrame (the whole
  /// grid is not redrawn per event; only the affected row's nodes are patched).
  const progressPending = new Map(); // job id → latest event
  let progressRaf = 0;

  /// Home page "Active downloads" box: count + total speed of downloading jobs.
  /// The speed shows only while data actually flows; otherwise the normal caption returns.
  function updateActiveStat() {
    const num = $("#st-active");
    if (!num) return;
    const all = Array.from(jobs.values());
    num.textContent = all.filter((j) => isActive(j.status)).length;
    const cap = $("#st-active-cap");
    if (!cap) return;
    const speed = all.reduce((a, j) => a + (j.status === "running" && j.speed_bps > 0 ? j.speed_bps : 0), 0);
    if (speed > 0) {
      cap.textContent = t("stat.speed", { speed: humanSize(speed), unit: t("common.perSec") });
      cap.classList.add("live");
    } else {
      cap.textContent = cap.dataset.idle || "";
      cap.classList.remove("live");
    }
  }

  function patchProgress(d) {
    const j = jobs.get(d.job_id);
    if (j) {
      j.downloaded = d.downloaded;
      if (d.total) j.size = d.total;
      j.speed_bps = d.speed;
      j.eta_secs = d.speed > 0 && d.total ? (d.total - d.downloaded) / d.speed : null;
      if (j.status === "queued") j.status = "running";
    }
    progressPending.set(d.job_id, d);
    if (!progressRaf) progressRaf = requestAnimationFrame(flushProgress);
  }

  function flushProgress() {
    progressRaf = 0;
    const repos = new Set();
    for (const [id, d] of progressPending) {
      const j = jobs.get(id);
      if (j) repos.add(j.repo_id);
      for (const row of $$(`.job[data-job="${CSS.escape(id)}"]`)) {
        const p = pct(d.downloaded, d.total);
        const bar = $(".bar", row);
        if (bar) bar.style.width = p.toFixed(1) + "%";
        const pctEl = $(".jp-pct", row);
        if (pctEl) pctEl.textContent = p.toFixed(0) + "%";
        const bytesEl = $(".jp-bytes", row);
        if (bytesEl) bytesEl.textContent = `${humanSize(d.downloaded)} / ${humanSize(d.total)}`;
        const rate = $(".job-rate", row);
        if (rate && j) {
          rate.innerHTML = d.speed > 0
            ? `${humanSize(d.speed)}/${t("common.perSec")}<br><span class="muted">${fmtEta(j.eta_secs)}</span>`
            : "";
        }
      }
    }
    progressPending.clear();
    // Queue page: update the affected group headers in place (no full re-render).
    for (const repo of repos) patchGroupHeader(repo);
    updateActiveStat();
  }

  // ------------------------------------------------------------------ queue grouping (by model)
  //
  // The Queue page renders one card per repo: all file jobs sharing a `repo_id` are
  // grouped; the header aggregates progress/speed, the body lists the file rows.
  // These helpers are shared by the queue render and the live SSE progress patch.

  /// Aggregate values of a group, computed fresh from its jobs on every render/patch.
  /// Done files count as fully downloaded; the speed is the sum of the running jobs.
  function groupAgg(g) {
    let totalBytes = 0, doneBytes = 0, speed = 0, left = 0, updated = 0;
    let running = 0, queued = 0, paused = 0, failed = 0, cancelled = 0, done = 0;
    for (const j of g.jobs) {
      const size = j.size || 0;
      totalBytes += size;
      doneBytes += j.status === "done" ? size : (j.downloaded || 0);
      if (j.status === "running") { running++; if (j.speed_bps > 0) speed += j.speed_bps; }
      else if (j.status === "queued") queued++;
      else if (j.status === "paused") paused++;
      else if (j.status === "failed") failed++;
      else if (j.status === "cancelled") cancelled++;
      else if (j.status === "done") done++;
      if (isActive(j.status)) left += Math.max(0, size - (j.downloaded || 0));
      if ((j.updated_at || 0) > updated) updated = j.updated_at || 0;
    }
    const bad = failed + cancelled;
    let status;
    if (running) status = "running";
    else if (queued || paused) status = "queued";
    else if (failed) status = "failed";
    else if (cancelled && done < g.jobs.length) status = "cancelled";
    else status = "done";
    // Order rank: running first, then queued, then failed/cancelled, then the rest.
    const rank = status === "running" ? 0 : status === "queued" ? 1 : status === "done" ? 3 : 2;
    return {
      totalBytes, doneBytes, speed, updated, status, rank,
      counts: { running, queued, paused, failed, cancelled, done },
      failedN: bad,
      p: pct(doneBytes, totalBytes),
      eta: speed > 0 ? left / speed : null,
    };
  }

  /// Build groups from a flat job list, each with its aggregate; ordered:
  /// running → queued → failed/cancelled → the rest, newest `updated_at` first.
  function buildGroups(all) {
    const map = new Map();
    for (const j of all) {
      const key = j.repo_id || "";
      let g = map.get(key);
      if (!g) { g = { repo_id: key, jobs: [] }; map.set(key, g); }
      g.jobs.push(j);
    }
    const groups = Array.from(map.values());
    for (const g of groups) g.agg = groupAgg(g);
    groups.sort((a, b) => (a.agg.rank - b.agg.rank) || (b.agg.updated - a.agg.updated));
    return groups;
  }

  /// Group status badge (the "failed" one carries the count: "Failed (n)").
  function groupBadge(agg) {
    if (agg.status === "failed") {
      return `<span class="badge failed">${esc(t("queue.failedBadge", { n: agg.failedN }))}</span>`;
    }
    return `<span class="badge ${esc(agg.status)}">${esc(statusLabel(agg.status))}</span>`;
  }

  /// Live patch of one group header (bytes, percent, bar width, speed/ETA) from the
  /// current jobs map. No-op when the group is not rendered (other page/filter/page).
  function patchGroupHeader(repo) {
    const bytesEl = document.querySelector(`[data-gj-bytes="${CSS.escape(repo)}"]`);
    if (!bytesEl) return;
    const gJobs = [];
    for (const j of jobs.values()) if (j.repo_id === repo) gJobs.push(j);
    const agg = groupAgg({ jobs: gJobs });
    bytesEl.textContent = `${humanSize(agg.doneBytes)} / ${humanSize(agg.totalBytes)}`;
    const pctEl = document.querySelector(`[data-gj-pct="${CSS.escape(repo)}"]`);
    if (pctEl) pctEl.textContent = agg.p.toFixed(0) + "%";
    const bar = document.querySelector(`[data-gj-bar="${CSS.escape(repo)}"]`);
    if (bar) {
      bar.style.width = agg.p.toFixed(1) + "%";
      bar.classList.toggle("done", agg.status === "done");
      bar.classList.toggle("failed", agg.status === "failed");
    }
    const rateEl = document.querySelector(`[data-gj-rate="${CSS.escape(repo)}"]`);
    if (rateEl) {
      rateEl.textContent = agg.speed > 0
        ? t("queue.groupRate", { speed: humanSize(agg.speed), unit: t("common.perSec"), eta: fmtEta(agg.eta) })
        : "";
    }
  }

  /// `limit` (optional): the Queue page passes 5000 so all files of large models are
  /// grouped correctly; other callers keep the server default (200).
  async function loadJobs(limit) {
    const r = await api("/dash/jobs" + (limit ? "?limit=" + encodeURIComponent(limit) : ""));
    jobs.clear();
    for (const j of r.jobs || []) jobs.set(j.id, j);
    const active = (r.jobs || []).filter((j) => isActive(j.status)).length;
    const nav = $("#nav-active");
    if (nav) {
      nav.textContent = active;
      nav.classList.toggle("hidden", active === 0);
    }
    return r.jobs || [];
  }

  // ------------------------------------------------------------------ live connection (SSE)

  const handlers = { progress: [], status: [] };

  function connectEvents() {
    const conn = $("#conn");
    const es = new EventSource("/dash/events");
    es.onopen = () => { conn && (conn.className = "conn on", conn.title = t("conn.on")); };
    es.onerror = () => {
      // EventSource reconnects on its own; only update the indicator.
      conn && (conn.className = "conn off", conn.title = t("conn.off"));
    };
    es.onmessage = (ev) => {
      let d;
      try { d = JSON.parse(ev.data); } catch { return; }
      if (d.type === "progress") {
        patchProgress(d);
        handlers.progress.forEach((f) => f(d));
      } else if (d.type === "job_status" || d.type === "queue" || d.type === "resync") {
        if (d.type === "job_status" && d.job && d.job.status === "failed") {
          toast(t("job.failedToast", { path: d.job.path }), "err");
        }
        handlers.status.forEach((f) => f(d));
      }
    };
    window.addEventListener("beforeunload", () => es.close());
  }

  // ------------------------------------------------------------------ shared actions

  document.addEventListener("click", async (e) => {
    const btn = e.target.closest("[data-action]");
    if (!btn) return;
    const action = btn.dataset.action;
    if (action === "copy") {
      copyText(btn.dataset.text || "");
    } else if (action === "cancel-job" || action === "retry-job") {
      const id = btn.dataset.id;
      const verb = action === "cancel-job" ? "cancel" : "retry";
      btn.disabled = true;
      try {
        await postJSON(`/dash/jobs/${encodeURIComponent(id)}/${verb}`);
        toast(verb === "cancel" ? t("job.cancelled") : t("job.requeued"), "ok");
        handlers.status.forEach((f) => f({ type: "resync" }));
      } catch (err) {
        toast(t("err.prefix", { msg: err.message }), "err");
        btn.disabled = false;
      }
    } else if (action === "cancel-group" || action === "retry-group") {
      // Queue groups: the same per-job endpoints, run sequentially over every
      // active (cancel) or failed/cancelled (retry) job of the repo; one toast at the end.
      const repo = btn.dataset.repo || "";
      const cancel = action === "cancel-group";
      const targets = Array.from(jobs.values()).filter((j) =>
        j.repo_id === repo && (cancel ? isActive(j.status) : j.status === "failed" || j.status === "cancelled"));
      if (!targets.length) return;
      btn.disabled = true;
      let errMsg = "";
      for (const j of targets) {
        try {
          await postJSON(`/dash/jobs/${encodeURIComponent(j.id)}/${cancel ? "cancel" : "retry"}`);
        } catch (err) {
          if (!errMsg) errMsg = err.message;
        }
      }
      if (errMsg) toast(t("err.prefix", { msg: errMsg }), "err");
      else toast(cancel ? t("job.cancelled") : t("job.requeued"), "ok");
      handlers.status.forEach((f) => f({ type: "resync" }));
    }
  });

  async function pruneNow(btn) {
    if (btn) { btn.disabled = true; btn.textContent = t("prune.working"); }
    try {
      const r = await postJSON("/dash/maintenance/prune");
      const rep = r.report || {};
      const msg = t("prune.done", { n: rep.blobs_deleted || 0, size: humanSize(rep.bytes_freed || 0) });
      toast(msg, "ok");
      const out = $("#prune-result");
      if (out) { out.classList.remove("hidden"); out.innerHTML = `<span class="badge done">${esc(msg)}</span>`; }
      return msg;
    } catch (err) {
      toast(t("prune.err", { msg: err.message }), "err");
    } finally {
      if (btn) { btn.disabled = false; btn.textContent = t("prune.btn"); }
    }
  }

  /// Update notification: desktop notification (if granted) + the badge in the panel.
  /// Warns once per session per repo (localStorage).
  function notifyUpdates(list) {
    if (!list.length) return;
    try {
      const seen = JSON.parse(localStorage.getItem("cf-seen-updates") || "{}");
      const fresh = list.filter((r) => seen[r.repo_id] !== (r.extra?.latest_sha || "1"));
      if (!fresh.length) return;
      const names = fresh.slice(0, 3).map((r) => r.repo_id).join(", ");
      toast(t("upd.toast", { n: fresh.length, names, more: fresh.length > 3 ? "…" : "" }), "ok");
      fresh.forEach((r) => (seen[r.repo_id] = r.extra?.latest_sha || "1"));
      localStorage.setItem("cf-seen-updates", JSON.stringify(seen));
      if ("Notification" in window && Notification.permission === "granted") {
        new Notification(t("upd.notif"), {
          body: list.map((r) => r.repo_id).slice(0, 5).join("\n"),
          tag: "cosmicface-updates",
        });
      }
    } catch {}
  }

  // ------------------------------------------------------------------ catalog

  api("/dash/me").then((me) => {
    const chip = $("#me-chip");
    if (!chip) return;
    chip.innerHTML = `${esc(me.username)}${me.admin ? ` <span class="badge done">${esc(t("me.admin"))}</span>` : ""}`;
  }).catch(() => {});
  connectEvents();

  // ------------------------------------------------------------------ shared: makers, card, empty state


  const KIND_ICONS = {
    model: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M12 2 3 7v10l9 5 9-5V7Z"/><path d="M3 7l9 5 9-5"/><path d="M12 12v10"/></svg>`,
    dataset: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="m12 3 9 5-9 5-9-5Z"/><path d="m3 12 9 5 9-5"/><path d="m3 16.5 9 5 9-5"/></svg>`,
  };

  /// Chips for the downloaded versions of a repo (`r.variants`, from
  /// `Catalog::repo_variants`): at most 4, then "+N". A version that is only partly on
  /// disk gets the `partial` class and its stored/total count, so a multi-quant repo
  /// downloaded on purpose (only Q4_K_M + Q6_K) does not read like a broken download.
  function variantChips(variants) {
    const list = variants || [];
    const chips = list.slice(0, 4).map((v) => {
      const part = v.stored_files < v.total_files;
      return `<span class="vchip${part ? " partial" : ""}" title="${esc(humanSize(v.stored_size))}">`
        + `${esc(v.name)}${part ? ` <small>${v.stored_files}/${v.total_files}</small>` : ""}</span>`;
    });
    if (list.length > 4) chips.push(`<span class="vchip more">+${list.length - 4}</span>`);
    return chips.join("");
  }

  /// Last download date under the foot row: muted 12px, exact date+time as tooltip.
  /// Omitted when there is nothing on disk (no `last_downloaded_at` or zero stored files).
  function downloadedRow(r) {
    if (!r.last_downloaded_at || !r.stored_count) return "";
    const d = new Date(r.last_downloaded_at * 1000);
    const date = d.toLocaleDateString(LOCALE(), { day: "numeric", month: "short", year: "numeric" });
    const full = d.toLocaleString(LOCALE(), { dateStyle: "long", timeStyle: "short" });
    return `<div class="repo-date"><time datetime="${esc(d.toISOString())}" title="${esc(full)}">${esc(t("repo.downloadedAt", { date }))}</time></div>`;
  }

  /// Card foot. With versions: the chip row, then "size on disk" + "N files in repo";
  /// the progress bar only while a job runs (a partly downloaded repo is not incomplete).
  /// Without versions (datasets, plain safetensors repos) the original row stays as it was.
  function repoFoot(r, complete, p) {
    const bar = `<div class="progress thin"><div class="bar ${complete ? "done" : "partial"}" style="width:${Math.max(p, r.stored_size > 0 ? 2 : 0).toFixed(1)}%"></div></div>`;
    const variants = r.variants || [];
    if (!variants.length) {
      return `<div class="repo-foot">
    <div class="repo-foot-row">
      <span><b>${r.stored_count}</b> / ${r.file_count} ${esc(t("common.files"))}</span>
      <span><b>${humanSize(r.stored_size)}</b> / ${humanSize(r.total_size)}</span>
    </div>
    ${downloadedRow(r)}
    ${bar}
  </div>`;
    }
    return `<div class="repo-foot">
    <div class="repo-variants">${variantChips(variants)}</div>
    <div class="repo-foot-row">
      <span><b>${humanSize(r.stored_size)}</b> ${esc(t("repo.onDisk"))}</span>
      <span>${esc(t("repo.inRepo", { n: r.file_count }))}</span>
    </div>
    ${downloadedRow(r)}
    ${r.active_job ? bar : ""}
  </div>`;
  }

  function repoCard(r) {
    const x = r.extra || {};
    const id = r.id || "";
    const full = r.repo_id || "";
    const slash = full.indexOf("/");
    const name = slash >= 0 ? full.slice(slash + 1) : full;
    const org = slash >= 0 ? full.slice(0, slash) : (r.kind === "dataset" ? "dataset" : "model");
    const p = r.total_size > 0 ? pct(r.stored_size, r.total_size) : 0;
    const complete = r.stored_count > 0 && r.stored_count === r.file_count;
    const tags = (x.tags || []).slice(0, 3).map((tg) => `<span class="badge tag">${esc(tg)}</span>`).join("")
      + ((x.tags || []).length > 3 ? `<span class="badge">+${x.tags.length - 3}</span>` : "");
    return `<article class="repo-card ${esc(r.kind)} ${x.hidden ? "is-hidden" : ""}"
      data-action="detail" data-id="${esc(id)}" role="button" tabindex="0" aria-label="${esc(full)}">
  <div class="repo-card-head">
    <div class="repo-icon">${KIND_ICONS[r.kind] || KIND_ICONS.model}</div>
    <div class="repo-title">
      <div class="name" title="${esc(full)}">${esc(name)}</div>
      <div class="org">${esc(makerName(org))}</div>
    </div>
    <svg class="go" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 6 6 6-6 6"/></svg>
  </div>
  <div class="repo-badges">
    <span class="badge ${esc(r.kind)}">${r.kind === "dataset" ? "dataset" : "model"}</span>
    ${r.active_job ? `<span class="badge running">${esc(t("repo.downloading"))}</span>` : ""}
    ${r.update_available ? `<span class="badge upd" title="${esc(t("repo.updateTip"))}">${esc(t("repo.update"))}</span>` : ""}
    ${x.pinned ? `<span class="badge pinned" title="${esc(t("repo.pinnedTip"))}">${esc(t("repo.pinned"))}</span>` : ""}
    ${x.hidden ? `<span class="badge hiddenb" title="${esc(t("repo.hiddenTip"))}">${esc(t("repo.hidden"))}</span>` : ""}
    ${tags}
  </div>
  ${x.notes ? `<div class="repo-notes">${esc(x.notes)}</div>` : ""}
  ${repoFoot(r, complete, p)}
</article>`;
  }

  /// Maker tile (not a card, smaller): 40px initial + display name + "N models · size".
  function makerTile(m) {
    const name = makerName(m.org);
    const initial = Array.from(name)[0] ? Array.from(name)[0].toUpperCase() : "?";
    const meta = t("models.makerMeta", { n: m.repo_count, size: humanSize(m.stored_size) });
    return `<a class="maker-tile" href="/models/${encodeURIComponent(m.org)}" aria-label="${esc(name)}">
  <span class="maker-initials" aria-hidden="true">${esc(initial)}</span>
  <span class="maker-text">
    <span class="maker-name">${esc(name)}</span>
    <span class="maker-meta">${esc(meta)}</span>
  </span>
</a>`;
  }

  /// Empty grid state: centered icon + sentences (DESIGN.md empty state).
  function gridEmpty(iconPath, lines) {
    return `<div class="grid-empty">
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">${iconPath}</svg>
      ${lines.map((l) => `<p${l.muted ? ' class="muted small"' : ""}>${esc(l.text)}</p>`).join("")}
    </div>`;
  }
  const EMPTY_BOX_ICON = '<path d="M20 13h-4l-2 3h-4l-2-3H4"/><path d="M5.5 6.5h13L20 13v5a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2v-5Z"/>';

  /// Set when initDetail opens: Enter/Space on card grids opens the dialog.
  let detailOpener = null;

  /// Opens the detail dialog with Enter/Space on card grids.
  function attachCardKeys(sel) {
    const box = $(sel);
    if (!box) return;
    box.addEventListener("keydown", (e) => {
      const card = e.target.closest(".repo-card");
      if (card && (e.key === "Enter" || e.key === " ")) {
        e.preventDefault();
        if (detailOpener) detailOpener(card.dataset.id);
      }
    });
  }

  /// Top bar update badge + desktop notification: `/dash/updates` (a full catalog
  /// scan is not needed; list pages no longer fetch all repos).
  async function loadUpdateBadge() {
    try {
      const r = await api("/dash/updates");
      const list = (r.updates || []).map((u) => ({ repo_id: u.repo_id, extra: { latest_sha: u.latest } }));
      const navUpd = $("#nav-updates");
      if (navUpd) {
        navUpd.classList.toggle("hidden", list.length === 0);
        const badge = $("#nav-upd");
        if (badge) badge.textContent = list.length;
      }
      notifyUpdates(list);
    } catch {}
  }

  function initCatalog() {

    // Hero example chips: fill the input on click (do not submit).
    const EXAMPLES = ["Qwen/Qwen3-8B", "google/gemma-3-4b-it", "openai/whisper-large-v3"];
    const exBox = $("#hero-examples");
    if (exBox) {
      exBox.innerHTML = `<span class="ex-label">${esc(t("common.examples"))}</span>` +
        EXAMPLES.map((id) => `<button type="button" class="chip example" data-example="${esc(id)}">${esc(id)}</button>`).join("");
      exBox.addEventListener("click", (e) => {
        const b = e.target.closest("[data-example]");
        if (!b) return;
        const inp = $("#hf-url");
        inp.value = b.dataset.example;
        inp.focus();
      });
    }

    const renderRecent = () => {
      const box = $("#recent-jobs");
      const list = Array.from(jobs.values()).slice(0, 3);
      box.classList.add("compact");
      box.innerHTML = list.length
        ? list.map((j) => jobHTML(j, true)).join("")
        : `<div class="activity-empty">
             <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M20 13h-4l-2 3h-4l-2-3H4"/><path d="M5.5 6.5h13L20 13v5a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2v-5Z"/></svg>
             <span>${esc(t("recent.empty"))}</span>
           </div>`;
      box.removeAttribute("aria-busy");
      updateActiveStat();
    };

    let freeBytes = null;

    // Home page: the 3 most recent repos + makers + stats. The full repo list
    // lives on the `/models` pages (DESIGN.md catalog structure, 2026-12-12).
    const loadHome = async () => {
      const r = await api("/dash/repos?sort=recent&per_page=3");
      const items = r.items || [];
      freeBytes = r.free_bytes;
      $("#st-stored").textContent = humanSize(r.stored_bytes || 0);
      $("#st-free").textContent = r.free_bytes != null ? humanSize(r.free_bytes) : "—";
      $("#st-repos").textContent = r.total || 0;
      const box = $("#recent-cards");
      box.innerHTML = items.length
        ? items.map(repoCard).join("")
        : gridEmpty(EMPTY_BOX_ICON, [
            { text: t("repo.libraryEmpty") },
            { text: t("repo.pasteLink"), muted: true },
          ]);
      box.removeAttribute("aria-busy");
    };

    const loadMakers = async () => {
      const m = await api("/dash/makers");
      const list = m.makers || [];
      const box = $("#makers-grid");
      box.innerHTML = list.length
        ? list.map(makerTile).join("")
        : gridEmpty(EMPTY_BOX_ICON, [{ text: t("makers.empty") }]);
      box.removeAttribute("aria-busy");
    };

    const refresh = async () => {
      try {
        await Promise.all([loadHome(), loadMakers(), loadJobs().then(renderRecent), loadUpdateBadge()]);
      } catch (err) {
        toast(t("data.err", { msg: err.message }), "err");
      }
    };
    refresh();
    const refreshSoon = debounce(refresh, 400);
    handlers.status.push(refreshSoon);
    handlers.progress.push(() => {});
    attachCardKeys("#recent-cards");

    // ---- preview + file selection
    const pv = { data: null, selected: new Set(), quants: new Map(), active: new Set(), url: "" };

    function quantOf(path) {
      const parts = path.split("/");
      const base = parts[parts.length - 1];
      if (!/\.gguf$/i.test(base)) return null;
      if (/^mmproj/i.test(base)) return "mmproj";
      const stem = base.replace(/\.gguf$/i, "").replace(/-\d{5}-of-\d{5}$/i, "");
      const re = /(?:^|[-_.])((?:UD-)?(?:I?Q\d+(?:_[A-Z0-9]+)*|TQ\d_\d|BF16|F16|F32|FP16|FP8|MXFP\d(?:_MOE)?))$/i;
      let m = stem.match(re);
      if (!m && parts.length > 1) m = ("-" + parts[parts.length - 2]).match(re);
      return m ? m[1].toUpperCase() : stem;
    }

    // Side files belonging to a quant (e.g. Strata's `…-IQ3_S.rco-allocation.txt`).
    function sidecarOf(path, quants) {
      const base = path.split("/").pop().toUpperCase();
      for (const q of quants) {
        if (q === "mmproj") continue;
        const re = new RegExp("(^|[-_.])" + q.replace(/[.*+?^${}()|[\]\\]/g, "\\$&") + "([-_.]|$)");
        if (re.test(base)) return q;
      }
      return null;
    }

    function renderPreview() {
      const d = pv.data;
      const box = $("#preview");
      const chips = Array.from(pv.quants.entries())
        .sort((a, b) => a[1].size - b[1].size)
        .map(([q, info]) => `<button type="button" class="chip ${pv.active.has(q) ? "on" : ""}" data-quant="${esc(q)}">${esc(q)} <small>${humanSize(info.size)}</small></button>`)
        .join("");
      box.className = "preview";
      box.innerHTML = `
<div class="preview-head">
  <h3>${esc(d.repo)}</h3>
  <span class="badge ${esc(d.kind)}">${esc(d.kind)}</span>
  ${d.license ? `<span class="badge">${esc(d.license)}</span>` : ""}
  ${d.gated ? `<span class="badge gated" title="${esc(t("preview.gatedTip"))}">gated</span>` : ""}
  <span class="muted small">${esc(t("preview.fileCount", { n: d.files.length, size: humanSize(d.total_size) }))}</span>
  <button type="button" class="icon-btn" data-pv="close" style="margin-left:auto" aria-label="${esc(t("common.close"))}">×</button>
</div>
<div class="preview-tools">
  ${chips ? `<div><div class="muted small" style="margin-bottom:6px">${esc(t("preview.quantHint"))}</div><div class="chips">${chips}</div></div>` : ""}
  <div class="tool-row">
    <input type="search" id="pv-filter" placeholder="${esc(t("preview.filterPh"))}" value="${esc(pv.filter || "")}">
    <button type="button" class="btn small" data-pv="select-visible">${esc(t("preview.selectVisible"))}</button>
    <button type="button" class="btn small ghost" data-pv="clear">${esc(t("preview.clear"))}</button>
  </div>
</div>
<div class="file-list" id="pv-files"></div>
<div class="preview-foot">
  <div class="sel-info" id="pv-info"></div>
  <button type="button" class="btn primary" data-pv="enqueue" id="pv-enqueue">${esc(t("preview.enqueue"))}</button>
</div>`;
      renderFiles();
    }

    function visibleFiles() {
      const f = (pv.filter || "").trim().toLowerCase();
      if (!f) return pv.data.files;
      const terms = f.split(",").map((s) => s.trim()).filter(Boolean);
      return pv.data.files.filter((file) => terms.some((t) => {
        const p = file.path.toLowerCase();
        if (t.includes("*")) {
          const re = new RegExp("^" + t.split("*").map((x) => x.replace(/[.+?^${}()|[\]\\]/g, "\\$&")).join(".*") + "$");
          return re.test(p) || re.test(p.split("/").pop());
        }
        return p.includes(t);
      }));
    }

    function renderFiles() {
      const files = visibleFiles();
      $("#pv-files").innerHTML = files.length ? files.map((f) => {
        const on = pv.selected.has(f.path);
        return `<label class="file-row ${f.stored ? "is-stored" : ""}">
  <input type="checkbox" data-path="${esc(f.path)}" ${on || f.stored ? "checked" : ""} ${f.stored ? "disabled" : ""}>
  <code title="${esc(f.path)}">${esc(f.path)}</code>
  ${f.stored ? `<span class="badge stored">${esc(t("preview.stored"))}</span>` : "<span></span>"}
  <span class="size">${humanSize(f.size)}</span>
</label>`;
      }).join("") : `<div class="empty">${esc(t("preview.noFilesMatch"))}</div>`;
      updateInfo();
    }

    function updateInfo() {
      let n = 0, size = 0;
      for (const f of pv.data.files) {
        if (pv.selected.has(f.path) && !f.stored) { n++; size += f.size; }
      }
      const warn = freeBytes != null && size > freeBytes
        ? ` <span class="warn-text">${esc(t("preview.warnSpace", { size: humanSize(freeBytes) }))}</span>` : "";
      $("#pv-info").innerHTML = n
        ? `<b>${n}</b> ${esc(t("common.selectedFiles"))} · <b>${humanSize(size)}</b>${warn}`
        : `<span class="muted">${esc(t("preview.pickFiles"))}</span>`;
      const b = $("#pv-enqueue");
      b.disabled = n === 0;
      b.textContent = n ? t("preview.enqueueN", { n }) : t("preview.enqueue");
    }

    function setQuant(q, on) {
      if (on) pv.active.add(q); else pv.active.delete(q);
      for (const f of pv.quants.get(q).files) {
        if (on) pv.selected.add(f); else pv.selected.delete(f);
      }
      renderPreview();
    }

    $("#add-form").addEventListener("submit", async (e) => {
      e.preventDefault();
      const url = $("#hf-url").value.trim();
      if (!url) return;
      const btn = $("#preview-btn");
      const box = $("#preview");
      btn.disabled = true;
      btn.textContent = t("preview.previewing");
      box.className = "preview";
      box.innerHTML = `<div class="empty">${esc(t("preview.fetching"))}</div>`;
      try {
        const d = await postJSON("/dash/preview", { url });
        pv.data = d;
        pv.url = `https://huggingface.co/${d.kind === "dataset" ? "datasets/" : ""}${d.repo}`;
        pv.selected = new Set();
        pv.active = new Set();
        pv.filter = "";
        pv.quants = new Map();
        for (const f of d.files) {
          const q = quantOf(f.path);
          if (!q) continue;
          if (!pv.quants.has(q)) pv.quants.set(q, { size: 0, files: [] });
          const e = pv.quants.get(q);
          e.size += f.size;
          e.files.push(f.path);
        }
        const qs = Array.from(pv.quants.keys());
        for (const f of d.files) {
          if (quantOf(f.path)) continue;
          const side = sidecarOf(f.path, qs);
          if (side) { pv.quants.get(side).files.push(f.path); continue; }
          // In GGUF repos select the small helper files (README, config…) by default;
          // in non-GGUF repos select everything.
          if (!qs.length || f.size < 20 * 1024 * 1024) pv.selected.add(f.path);
        }
        renderPreview();
      } catch (err) {
        box.innerHTML = `<div class="empty"><span class="badge failed">${esc(t("common.error"))}</span> ${esc(err.message)}</div>`;
      } finally {
        btn.disabled = false;
        btn.textContent = t("preview.previewBtn");
      }
    });

    $("#preview").addEventListener("click", async (e) => {
      const chip = e.target.closest("[data-quant]");
      if (chip) { setQuant(chip.dataset.quant, !pv.active.has(chip.dataset.quant)); return; }
      // The name cannot be `t`: it would shadow the translation function.
      const el = e.target.closest("[data-pv]");
      if (!el) return;
      const act = el.dataset.pv;
      if (act === "close") {
        $("#preview").className = "hidden";
      } else if (act === "select-visible") {
        visibleFiles().forEach((f) => pv.selected.add(f.path));
        renderFiles();
      } else if (act === "clear") {
        pv.selected.clear();
        pv.active.clear();
        renderPreview();
      } else if (act === "enqueue") {
        const files = pv.data.files.filter((f) => pv.selected.has(f.path) && !f.stored).map((f) => f.path);
        if (!files.length) return;
        el.disabled = true;
        el.textContent = t("preview.adding");
        try {
          const r = await postJSON("/dash/queue", { url: pv.url, files });
          toast(t("preview.added", { n: r.added, skipped: r.skipped ? t("preview.skipped", { n: r.skipped }) : "" }), "ok");
          $("#preview").className = "hidden";
          $("#hf-url").value = "";
          refresh();
        } catch (err) {
          toast(t("preview.addErr", { msg: err.message }), "err");
          el.disabled = false;
          updateInfo();
        }
      }
    });

    $("#preview").addEventListener("change", (e) => {
      const cb = e.target.closest("input[type=checkbox][data-path]");
      if (!cb) return;
      if (cb.checked) pv.selected.add(cb.dataset.path); else pv.selected.delete(cb.dataset.path);
      updateInfo();
    });

    $("#preview").addEventListener("input", debounce((e) => {
      if (e.target.id !== "pv-filter") return;
      pv.filter = e.target.value;
      renderFiles();
    }, 120));

    initDetail(refresh);
  }

  // ------------------------------------------------------------------ model detail dialog (shared)

  /// Model detail dialog (native <dialog>: Esc, focus and backdrop handled by the browser).
  /// Shared by the catalog and list pages (`/models`, `/models/{org}`).
  /// `onChange`: callback that refreshes the list after actions like deleting a repo.
  function initDetail(onChange) {
    const dlg = $("#detail");
    let current = null; // { id, data }
    let tab = "files";
    const selected = new Set();

    dlg.addEventListener("click", (e) => {
      if (e.target === dlg) dlg.close(); // click on the backdrop
    });
    dlg.addEventListener("close", () => selected.clear());

    document.addEventListener("click", async (e) => {
      const btn = e.target.closest("[data-action]");
      if (!btn) return;
      if (btn.dataset.action === "close-detail") {
        dlg.close();
      } else if (btn.dataset.action === "add-more") {
        // The hero exists only on the home page: fill the form to add the missing files.
        dlg.close();
        const inp = $("#hf-url");
        if (inp && $("#add-form")) {
          inp.value = btn.dataset.url;
          $("#add-form").requestSubmit();
          window.scrollTo({ top: 0, behavior: "smooth" });
        }
      } else if (btn.dataset.action === "detail") {
        openDetail(btn.dataset.id);
      }
    });

    // Tabs on their own row; clicking only changes the selected tab.
    $("#detail-tabs").addEventListener("click", (e) => {
      const tabEl = e.target.closest("[data-dtab]");
      if (!tabEl) return;
      tab = tabEl.dataset.dtab;
      renderDetail();
    });

    // Actions inside the detail window (delegation).
    $("#detail-body").addEventListener("click", async (e) => {
      const act = e.target.closest("[data-dact]")?.dataset.dact;
      if (!act || !current) return;
      const id = current.id;
      if (act === "check-update") {
        e.target.disabled = true;
        try {
          const r = await postJSON(`/dash/repos/${encodeURIComponent(id)}/update/check`);
          toast(r.update_available ? t("detail.newVersion", { rev: String(r.latest).slice(0, 12) }) : (r.error ? t("err.prefix", { msg: r.error }) : t("detail.upToDate")), r.error ? "err" : "ok");
          await openDetail(id);
        } catch (err) { toast(t("upd.err", { msg: err.message }), "err"); }
      } else if (act === "apply-update") {
        const b = e.target;
        b.disabled = true;
        b.textContent = t("detail.applying");
        try {
          const r = await postJSON(`/dash/repos/${encodeURIComponent(id)}/update`);
          toast(r.added ? t("detail.queuedForUpdate", { n: r.added }) : t("detail.alreadyUpToDate"), "ok");
          await openDetail(id);
        } catch (err) { toast(t("detail.updateErr", { msg: err.message }), "err"); b.disabled = false; b.textContent = t("detail.updateBtn"); }
      } else if (act === "delete-selected") {
        const paths = Array.from(selected);
        if (!paths.length) return;
        if (!confirm(t("detail.confirmDeleteFiles", { n: paths.length }))) return;
        try {
          const r = await api(`/dash/repos/${encodeURIComponent(id)}/files`, {
            method: "DELETE", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ paths }),
          });
          toast(t("detail.filesDeleted", { n: r.report?.files || paths.length, size: humanSize(r.report?.bytes_freed || 0) }), "ok");
          selected.clear();
          await openDetail(id);
        } catch (err) { toast(t("detail.deleteErr", { msg: err.message }), "err"); }
      } else if (act === "delete-repo") {
        const expect = current.data?.repo_id || "";
        const typed = $("#del-confirm")?.value || "";
        if (typed.trim() !== expect) { toast(t("detail.confirmRepoName", { name: expect }), "err"); return; }
        if (!confirm(t("detail.confirmDeleteRepo", { repo: expect }))) return;
        try {
          const r = await api(`/dash/repos/${encodeURIComponent(id)}/delete`, {
            method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ confirm: typed }),
          });
          try {
            const seen = JSON.parse(localStorage.getItem("cf-seen-updates") || "{}");
            delete seen[(current.data?.repo_id) || ""];
            localStorage.setItem("cf-seen-updates", JSON.stringify(seen));
          } catch {}
          toast(t("detail.repoDeleted", { size: humanSize(r.report?.bytes_freed || 0) }), "ok");
          dlg.close();
          if (onChange) onChange();
        } catch (err) { toast(t("detail.deleteErr", { msg: err.message }), "err"); }
      } else if (act === "delete-version") {
        const rev = e.target.dataset.rev;
        if (!confirm(t("detail.confirmDeleteVersion", { rev: String(rev).slice(0, 12) }))) return;
        try {
          const r = await api(`/dash/repos/${encodeURIComponent(id)}/versions/${encodeURIComponent(rev)}`, { method: "DELETE" });
          toast(t("detail.versionDeleted", { size: humanSize(r.report?.bytes_freed || 0) }), "ok");
          await openDetail(id);
        } catch (err) { toast(t("detail.deleteErr", { msg: err.message }), "err"); }
      } else if (act === "save-edit") {
        const tags = ($("#ed-tags")?.value || "").split(",").map((t) => t.trim()).filter(Boolean);
        const body = {
          notes: $("#ed-notes")?.value || "",
          tags,
          pinned: !!$("#ed-pinned")?.checked,
          hidden: !!$("#ed-hidden")?.checked,
          ollama_name: $("#ed-ollama")?.value || "",
        };
        e.target.disabled = true;
        try {
          await postJSON(`/dash/repos/${encodeURIComponent(id)}/edit`, body);
          toast(t("detail.saved"), "ok");
          await openDetail(id);
        } catch (err) { toast(t("detail.saveErr", { msg: err.message }), "err"); } finally { e.target.disabled = false; }
      }
    });

    $("#detail-body").addEventListener("change", (e) => {
      const cb = e.target.closest("input[data-dfile]");
      if (!cb) return;
      if (cb.checked) selected.add(cb.dataset.dfile); else selected.delete(cb.dataset.dfile);
      updateSelBar();
    });

    const updateSelBar = () => {
      const bar = $("#sel-bar");
      if (!bar) return;
      const n = selected.size;
      bar.classList.toggle("hidden", n === 0);
      if (n) bar.innerHTML = `<span><b>${n}</b> ${esc(t("common.selectedFiles"))}</span>
        <button class="btn small" data-dact="delete-selected">${esc(t("detail.deleteSelected"))}</button>`;
    };

    async function openDetail(id) {
      if (!current || current.id !== id) selected.clear();
      current = { id, data: null };
      const icon = $("#detail-icon");
      if (icon) icon.className = "repo-icon " + (id.startsWith("dataset/") ? "dataset" : "model");
      $("#detail-title").textContent = id.replace(/^(model|dataset)\//, "");
      $("#detail-sub").textContent = "";
      $("#detail-stats").innerHTML = "";
      $("#detail-tabs").innerHTML = "";
      $("#detail-body").innerHTML = skeletonRows(5);
      if (!dlg.open) dlg.showModal();
      try {
        const data = await api(`/dash/repos/${encodeURIComponent(id)}`);
        const versions = await api(`/dash/repos/${encodeURIComponent(id)}/versions`).catch(() => ({ versions: [] }));
        current.data = data;
        current.versions = versions.versions || [];
        renderDetail();
      } catch (err) {
        $("#detail-body").innerHTML = `<div class="empty"><span class="badge failed">${esc(t("common.error"))}</span> ${esc(err.message)}</div>`;
      }
    }

    function renderDetail() {
      const id = current.id;
      const r = current.data;
      const x = r.extra || {};
      const files = r.files || [];
      const stored = files.filter((f) => f.stored);
      $("#detail-sub").innerHTML =
        `<span class="badge ${esc(r.kind)}">${r.kind === "dataset" ? "dataset" : "model"}</span>` +
        `<span>${esc(t("detail.storedOf", { stored: stored.length, total: files.length }))}</span>` +
        (r.update_available ? `<span class="badge upd">${esc(t("detail.updateAvailable"))}</span>` : "");
      $("#detail-title").textContent = r.repo_id || id;
      $("#detail-stats").innerHTML =
        `<div class="detail-stat"><span>${esc(t("detail.statStored"))}</span><b>${esc(t("detail.statFiles", { stored: stored.length, total: files.length }))}</b></div>` +
        `<div class="detail-stat"><span>${esc(t("detail.statTotalSize"))}</span><b>${humanSize(r.total_size || 0)}</b></div>` +
        `<div class="detail-stat"><span>${esc(t("detail.statActiveVersion"))}</span><b><code>${esc((r.revision || "?").slice(0, 10))}</code></b></div>`;
      const tabBtn = (k, label) => `<button class="tab ${tab === k ? "active" : ""}" data-dtab="${k}">${esc(label)}</button>`;
      $("#detail-tabs").innerHTML = tabBtn("files", t("detail.tabFiles", { n: files.length })) +
        tabBtn("versions", t("detail.tabVersions", { n: current.versions.length })) +
        tabBtn("edit", t("detail.tabEdit")) + tabBtn("danger", t("detail.tabDelete"));
      let body = "";
      if (tab === "files") {
        const rows = files.map((f) => `<label class="file-row">
  <input type="checkbox" data-dfile="${esc(f.path)}" ${selected.has(f.path) ? "checked" : ""}>
  <code title="${esc(f.path)}">${esc(f.path)}</code>
  ${f.stored ? `<span class="badge stored">${esc(t("preview.stored"))}</span>` : `<span class="badge">${esc(t("detail.badgeMissing"))}</span>`}
  <span class="size">${humanSize(f.size)}</span>
</label>`).join("");
        // Downloaded versions above the file list: the same chips as on the card, so
        // the user sees which quants/folders are on disk before selecting files.
        const dlVersions = (r.variants || []).length
          ? `<h4>${esc(t("detail.versions"))}</h4><div class="repo-variants">${variantChips(r.variants)}</div>`
          : "";
        body = `<div class="section">
  ${dlVersions}
  <div id="sel-bar" class="confirm-row hidden"></div>
  <div class="file-list" style="max-height:420px">${rows || `<div class="empty">${esc(t("detail.noFiles"))}</div>`}</div>
  <div class="form-actions"><button class="btn small" data-action="add-more" data-url="https://huggingface.co/${r.kind === "dataset" ? "datasets/" : ""}${esc(r.repo_id)}">${esc(t("detail.addMissing"))}</button></div>
</div>`;
      } else if (tab === "versions") {
        const rows = current.versions.map((v) => `<tr>
  <td><code>${esc(String(v.revision).slice(0, 12))}</code> ${v.active ? `<span class="badge done">${esc(t("detail.versionActive"))}</span>` : ""}</td>
  <td class="num">${v.files}</td>
  <td class="num">${humanSize(v.size)}</td>
  <td>${new Date((v.modified || 0) * 1000).toLocaleString(LOCALE())}</td>
  <td class="row-actions">${v.active ? `<span class="muted small">${esc(t("detail.activeVersionNote"))}</span>` : `<button class="btn small ghost danger" data-dact="delete-version" data-rev="${esc(v.revision)}">${esc(t("common.delete"))}</button>`}</td>
</tr>`).join("");
        body = `<div class="section">
  <p class="note">${esc(t("detail.versionsNote"))}</p>
  <div class="table-wrap"><table>
    <thead><tr><th>${esc(t("detail.thVersion"))}</th><th class="num">${esc(t("detail.thFiles"))}</th><th class="num">${esc(t("detail.thSize"))}</th><th>${esc(t("detail.thDate"))}</th><th></th></tr></thead>
    <tbody>${rows || `<tr><td colspan="5" class="empty">${esc(t("detail.noVersions"))}</td></tr>`}</tbody></table></div>
</div>`;
      } else if (tab === "edit") {
        body = `<div class="section">
  <label class="note">${esc(t("detail.notesLabel"))} <input type="text" id="ed-notes" value="${esc(x.notes || "")}" placeholder="${esc(t("detail.notesPh"))}"></label>
  <label class="note">${esc(t("detail.tagsLabel"))} <input type="text" id="ed-tags" value="${esc((x.tags || []).join(", "))}" placeholder="${esc(t("detail.tagsPh"))}"></label>
  <label class="note">${esc(t("detail.ollamaLabel"))} <input type="text" id="ed-ollama" value="${esc(x.ollama_name || "")}" placeholder="${esc(t("detail.ollamaPh", { host: location.host }))}"></label>
  <label class="note"><span><input type="checkbox" id="ed-pinned" ${x.pinned ? "checked" : ""}> ${esc(t("detail.pin"))}</span> ${esc(t("detail.pinHelp"))}</label>
  <label class="note"><span><input type="checkbox" id="ed-hidden" ${x.hidden ? "checked" : ""}> ${esc(t("detail.hide"))}</span> ${esc(t("detail.hideHelp"))}</label>
  <p class="note">${esc(t("detail.updateNote"))}</p>
  <div class="form-actions"><button class="btn primary" data-dact="save-edit">${esc(t("common.save"))}</button></div>
</div>`;
      } else {
        body = `<div class="section">
  <div class="danger-zone">
    <h4>${esc(t("detail.deleteRepo"))}</h4>
    <p class="note">${esc(t("detail.deleteRepoNote"))}</p>
    <div class="confirm-row">
      <input type="text" id="del-confirm" placeholder="${esc(t("detail.confirmPh", { repo: r.repo_id || "" }))}">
      <button class="btn small danger" data-dact="delete-repo">${esc(t("detail.deleteForever"))}</button>
    </div>
  </div>
</div>`;
      }
      body += `<div class="section"><h4>${esc(t("detail.sectionUpdate"))}</h4>
  <div class="form-actions">
    <button class="btn small" data-dact="check-update">${esc(t("detail.checkOnHf"))}</button>
    ${r.update_available ? `<button class="btn small primary" data-dact="apply-update">${esc(t("detail.updateBtn"))}</button><span class="badge upd">${esc(t("detail.newVersionBadge"))}</span>` : ""}
  </div>
  ${r.update_available ? `<p class="note">${esc(t("detail.onlyChangedNote"))}</p>` : ""}
</div>`;
      body += `<div class="section"><h4>${esc(t("detail.sectionUsage"))}</h4>${snippet(usageFor(r))}</div>`;
      $("#detail-body").innerHTML = body;
      updateSelBar();
    }

    function usageFor(r) {
      const repoName = r.repo_id || "";
      const isDs = r.kind === "dataset";
      const stored = (r.files || []).filter((f) => f.stored);
      const first = stored[0]?.path || "config.json";
      return `export HF_ENDPOINT=${ORIGIN}\n` +
        `hf download ${isDs ? "--repo-type dataset " : ""}${repoName} ${first}\n\n` +
        `# Python\nimport os; os.environ["HF_ENDPOINT"]="${ORIGIN}"\n` +
        `from huggingface_hub import hf_hub_download\n` +
        `hf_hub_download("${repoName}", "${first}"${isDs ? ', repo_type="dataset"' : ""})`;
    }
    detailOpener = openDetail;
  }

  // ------------------------------------------------------------------ all models / maker

  /// `/models` and `/models/{org}`: the same list view. State lives in the URL query
  /// (`?sort=&page=&q=&kind=`); back/forward (popstate) and shared links open the
  /// same view (DESIGN.md catalog structure, 2026-12-12).
  function initModels() {
    const PER_PAGE = 10;
    const SORTS = ["recent", "name", "maker"];
    // Maker page: the org is in the path (the server validated the character set); the API gets an org filter.
    const pathOrg = decodeURIComponent(location.pathname.split("/")[2] || "");

    const state = { sort: "recent", q: "", kind: "", page: 1 };

    const readState = () => {
      const p = new URLSearchParams(location.search);
      const s = p.get("sort");
      state.sort = SORTS.includes(s) ? s : "recent";
      state.q = p.get("q") || "";
      const k = p.get("kind");
      state.kind = k === "model" || k === "dataset" ? k : "";
      const n = parseInt(p.get("page") || "1", 10);
      state.page = isFinite(n) && n > 1 ? n : 1;
    };

    const writeState = (push) => {
      const p = new URLSearchParams();
      p.set("sort", state.sort);
      if (state.q) p.set("q", state.q);
      if (state.kind) p.set("kind", state.kind);
      if (state.page > 1) p.set("page", String(state.page));
      const qs = p.toString();
      history[push ? "pushState" : "replaceState"](null, "", location.pathname + (qs ? "?" + qs : ""));
    };

    const syncControls = () => {
      const f = $("#repo-filter");
      if (f) f.value = state.q;
      const k = $("#repo-kind");
      if (k) k.value = state.kind;
      const s = $("#repo-sort");
      if (s) s.value = state.sort;
    };

    /// "← Previous · 1 … p-1 p p+1 … last · Next →": only first/last and a window around the current page.
    const renderPager = (total, page) => {
      const box = $("#pager");
      if (!box) return;
      const pages = Math.ceil(total / PER_PAGE);
      if (pages <= 1) { box.innerHTML = ""; return; }
      const nums = [1];
      for (let n = page - 1; n <= page + 1; n++) if (n > 1 && n < pages && !nums.includes(n)) nums.push(n);
      if (!nums.includes(pages)) nums.push(pages);
      nums.sort((a, b) => a - b);
      let h = "";
      let prev = 0;
      for (const n of nums) {
        if (n - prev > 1) h += `<span class="pager-gap" aria-hidden="true">…</span>`;
        h += `<button type="button" class="page-btn${n === page ? " on" : ""}" data-page="${n}"${n === page ? ' aria-current="page"' : ""}>${n}</button>`;
        prev = n;
      }
      box.innerHTML =
        `<button type="button" class="page-btn nav"${page > 1 ? ` data-page="${page - 1}"` : " disabled"}>${esc(t("models.prev"))}</button>` +
        h +
        `<button type="button" class="page-btn nav"${page < pages ? ` data-page="${page + 1}"` : " disabled"}>${esc(t("models.next"))}</button>`;
    };

    const load = async () => {
      const p = new URLSearchParams();
      p.set("sort", state.sort);
      p.set("page", String(state.page));
      p.set("per_page", String(PER_PAGE));
      if (state.q) p.set("q", state.q);
      if (state.kind) p.set("kind", state.kind);
      if (pathOrg) p.set("org", pathOrg);
      let r;
      try {
        r = await api("/dash/repos?" + p.toString());
      } catch (err) {
        toast(t("data.err", { msg: err.message }), "err");
        return;
      }
      const items = r.items || [];
      const total = r.total || 0;
      const count = $("#repo-count");
      if (count) {
        count.textContent = t("models.count", { n: total });
        count.classList.toggle("hidden", total === 0);
      }
      const filtered = Boolean(state.q || state.kind || pathOrg);
      const box = $("#repo-cards");
      box.innerHTML = items.length
        ? items.map(repoCard).join("")
        : gridEmpty(EMPTY_BOX_ICON, filtered
            ? [{ text: t("repo.noMatch") }, { text: t("repo.clearFilters"), muted: true }]
            : [{ text: t("repo.libraryEmpty") }, { text: t("repo.pasteLink"), muted: true }]);
      box.removeAttribute("aria-busy");
      renderPager(total, r.page || state.page);
    };

    const go = (push) => { writeState(push); load(); };

    // Maker page title: display name (mapping in ONE place: MAKER_NAMES).
    if (pathOrg) {
      const tt = $("#models-title-text");
      if (tt) tt.textContent = makerName(pathOrg);
    }

    readState();
    syncControls();
    load();
    loadJobs().catch(() => {});
    loadUpdateBadge();
    attachCardKeys("#repo-cards");
    initDetail(load);

    // Live updates: when job status changes, refresh card badges (active_job) and the nav
    // counter; progress bars are a no-op here because this page has no job rows
    // (global flushProgress does nothing — not an error).
    handlers.status.push(debounce(async () => {
      try { await loadJobs(); } catch {}
      await load();
    }, 400));

    // Toolbar: ~250ms debounce while typing a search; kind/sorting apply instantly.
    $("#repo-filter")?.addEventListener("input", debounce(() => {
      state.q = ($("#repo-filter").value || "").trim();
      state.page = 1;
      go(false);
    }, 250));
    $("#repo-kind")?.addEventListener("change", () => {
      state.kind = $("#repo-kind").value || "";
      state.page = 1;
      go(true);
    });
    $("#repo-sort")?.addEventListener("change", () => {
      const s = $("#repo-sort").value;
      state.sort = SORTS.includes(s) ? s : "recent";
      state.page = 1;
      go(true);
    });
    $("#pager")?.addEventListener("click", (e) => {
      const b = e.target.closest("[data-page]");
      if (!b || b.disabled) return;
      const n = parseInt(b.dataset.page, 10);
      if (!isFinite(n) || n < 1 || n === state.page) return;
      state.page = n;
      go(true);
      const box = $("#repo-cards");
      if (box) {
        box.scrollIntoView({
          behavior: window.matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth",
          block: "start",
        });
      }
    });

    // Toolbar actions moved over from the home page (behavior/confirm dialogs unchanged).
    $("#btn-check-updates")?.addEventListener("click", async (e) => {
      const b = e.currentTarget;
      b.disabled = true;
      b.textContent = t("upd.checking");
      try {
        const r = await postJSON("/dash/updates/check");
        const found = (r.results || []).filter((x) => x.update_available);
        toast(found.length ? t("upd.found", { n: found.length }) : t("upd.none"), "ok");
        await Promise.all([load(), loadUpdateBadge()]);
      } catch (err) {
        toast(t("upd.err", { msg: err.message }), "err");
      } finally {
        b.disabled = false;
        b.textContent = t("upd.checkBtn");
      }
    });
    $("#btn-prune")?.addEventListener("click", (e) => {
      if (confirm(t("prune.confirm"))) pruneNow(e.currentTarget);
    });

    // Back/forward button: URL → state → same view.
    window.addEventListener("popstate", () => {
      readState();
      syncControls();
      load();
    });
  }

  // ------------------------------------------------------------------ queue

  /// Queue page: one card per model (repo). A model with 257 files is one group with
  /// an aggregate header + a collapsible list of file rows, paginated 10 groups per
  /// page with the same pager as /models. UI state (filter, page, open/collapsed
  /// groups, "show more") survives the re-render that happens on every status event.
  function initQueue() {
    const PER_PAGE = 10;  // groups per page
    const MAX_ROWS = 8;   // file rows before the "Show N more" button
    let filter = "all";
    let page = 1;
    const openGroups = new Set();     // repo_ids the user opened explicitly
    const closedGroups = new Set();   // repo_ids the user collapsed explicitly
    const showMoreGroups = new Set(); // repo_ids where "Show N more" was clicked

    /// Default: expanded while anything is running/queued/failed; collapsed when all done.
    const isOpen = (repoId, agg) => {
      if (openGroups.has(repoId)) return true;
      if (closedGroups.has(repoId)) return false;
      return agg.rank <= 2;
    };

    /// Filter tabs work on GROUPS: active = any queued/running, done = all done,
    /// failed = any failed/cancelled.
    const matchFilter = (g) => {
      if (filter === "all") return true;
      if (filter === "active") return g.agg.counts.running > 0 || g.agg.counts.queued > 0;
      if (filter === "done") return g.agg.counts.done === g.jobs.length;
      return g.agg.counts.failed > 0 || g.agg.counts.cancelled > 0;
    };

    const groupHTML = (g) => {
      const agg = g.agg;
      const full = g.repo_id;
      // repo_id is "<kind>/<org>/<name>": drop the kind, then split org and name.
      const bare = full.replace(/^(model|dataset)\//, "");
      const slash = bare.indexOf("/");
      const name = slash >= 0 ? bare.slice(slash + 1) : bare;
      const org = slash >= 0 ? bare.slice(0, slash) : "";
      const open = isOpen(full, agg);
      const eRepo = esc(full);
      // Rows: running → queued → failed/cancelled → done; within a rank, newest first.
      const rowRank = (j) => (j.status === "running" ? 0
        : (j.status === "queued" || j.status === "paused") ? 1
        : (j.status === "failed" || j.status === "cancelled") ? 2 : 3);
      const rows = g.jobs.slice().sort((a, b) => (rowRank(a) - rowRank(b)) || ((b.updated_at || 0) - (a.updated_at || 0)));
      const visible = showMoreGroups.has(full) ? rows : rows.slice(0, MAX_ROWS);
      const hidden = rows.length - visible.length;
      let actions = "";
      if (agg.counts.running + agg.counts.queued + agg.counts.paused > 0) {
        actions += `<button type="button" class="btn small ghost danger" data-action="cancel-group" data-repo="${eRepo}">${esc(t("queue.cancelAll"))}</button>`;
      }
      if (agg.counts.failed + agg.counts.cancelled > 0) {
        actions += `<button type="button" class="btn small" data-action="retry-group" data-repo="${eRepo}">${esc(t("queue.retryFailed"))}</button>`;
      }
      const barCls = agg.status === "done" ? "done" : agg.status === "failed" ? "failed" : "";
      return `<section class="jg${open ? " is-open" : ""}" data-repo="${eRepo}">
  <div class="jg-head">
    <button type="button" class="jg-toggle" data-action="toggle-group" data-repo="${eRepo}" aria-expanded="${open ? "true" : "false"}">
      <svg class="jg-chevron" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m9 6 6 6-6 6"/></svg>
      <span class="jg-names">
        <span class="jg-name" title="${esc(bare)}">${esc(name)}</span>
        ${org ? `<span class="jg-maker">${esc(makerName(org))}</span>` : ""}
      </span>
    </button>
    ${groupBadge(agg)}
    <div class="jg-stats">
      <span><b>${agg.counts.done}</b> / ${g.jobs.length} ${esc(t("common.files"))}</span>
      <span data-gj-bytes="${eRepo}">${esc(humanSize(agg.doneBytes))} / ${esc(humanSize(agg.totalBytes))}</span>
    </div>
    <div class="jg-prog">
      <div class="jg-prog-text"><span class="jp-pct" data-gj-pct="${eRepo}">${agg.p.toFixed(0)}%</span></div>
      <div class="progress"><div class="bar ${barCls}" data-gj-bar="${eRepo}" style="width:${agg.p.toFixed(1)}%"></div></div>
      <div class="jg-rate" data-gj-rate="${eRepo}">${agg.speed > 0 ? esc(t("queue.groupRate", { speed: humanSize(agg.speed), unit: t("common.perSec"), eta: fmtEta(agg.eta) })) : ""}</div>
    </div>
    <div class="jg-actions">${actions}</div>
  </div>
  <div class="jg-body">
    ${visible.map((j) => jobHTML(j, false, true)).join("")}
    ${hidden > 0 ? `<div class="jg-more"><button type="button" class="btn small ghost" data-action="show-more" data-repo="${eRepo}">${esc(t("queue.showMore", { n: hidden }))}</button></div>` : ""}
  </div>
</section>`;
    };

    /// Same pager as /models: "← Prev · 1 … p-1 p p+1 … last · Next →".
    const renderPager = (total, cur) => {
      const box = $("#job-pager");
      if (!box) return;
      const pages = Math.ceil(total / PER_PAGE);
      if (pages <= 1) { box.innerHTML = ""; return; }
      const nums = [1];
      for (let n = cur - 1; n <= cur + 1; n++) if (n > 1 && n < pages && !nums.includes(n)) nums.push(n);
      if (!nums.includes(pages)) nums.push(pages);
      nums.sort((a, b) => a - b);
      let h = "";
      let prev = 0;
      for (const n of nums) {
        if (n - prev > 1) h += `<span class="pager-gap" aria-hidden="true">…</span>`;
        h += `<button type="button" class="page-btn${n === cur ? " on" : ""}" data-page="${n}"${n === cur ? ' aria-current="page"' : ""}>${n}</button>`;
        prev = n;
      }
      box.innerHTML =
        `<button type="button" class="page-btn nav"${cur > 1 ? ` data-page="${cur - 1}"` : " disabled"}>${esc(t("models.prev"))}</button>` +
        h +
        `<button type="button" class="page-btn nav"${cur < pages ? ` data-page="${cur + 1}"` : " disabled"}>${esc(t("models.next"))}</button>`;
    };

    const render = () => {
      const groups = buildGroups(Array.from(jobs.values())).filter(matchFilter);
      const pages = Math.max(1, Math.ceil(groups.length / PER_PAGE));
      if (page > pages) page = pages; // clamp when the count shrinks
      const slice = groups.slice((page - 1) * PER_PAGE, page * PER_PAGE);
      const box = $("#job-rows");
      box.innerHTML = slice.length
        ? slice.map(groupHTML).join("")
        : `<div class="empty">${esc(filter === "all" ? t("queue.empty") : t("queue.filterEmpty"))}</div>`;
      box.removeAttribute("aria-busy");
      renderPager(groups.length, page);
      renderSummary();
    };

    /// Totals over ALL jobs (not the filtered/paginated view) — unchanged behavior.
    const renderSummary = () => {
      const all = Array.from(jobs.values());
      const running = all.filter((j) => j.status === "running");
      const queued = all.filter((j) => j.status === "queued").length;
      const speed = running.reduce((a, j) => a + (j.speed_bps || 0), 0);
      const left = all.filter((j) => isActive(j.status)).reduce((a, j) => a + Math.max(0, (j.size || 0) - (j.downloaded || 0)), 0);
      $("#queue-summary").textContent = running.length || queued
        ? t("queue.summary", { running: running.length, queued, speed: humanSize(speed), unit: t("common.perSec"), left: humanSize(left) })
        : t("queue.none");
    };

    const refresh = async () => {
      // limit=5000: every file of large models must be present for correct grouping.
      try { await loadJobs(5000); render(); } catch (err) { toast(t("queue.err", { msg: err.message }), "err"); }
    };

    $("#job-tabs").addEventListener("click", (e) => {
      const el = e.target.closest("[data-filter]");
      if (!el) return;
      filter = el.dataset.filter;
      page = 1;
      $$(".tab", $("#job-tabs")).forEach((b) => b.classList.toggle("active", b === el));
      render();
    });

    // Group-local interactions (the per-job cancel/retry live in the global handler).
    $("#job-rows").addEventListener("click", (e) => {
      const tg = e.target.closest("[data-action='toggle-group']");
      if (tg) {
        const repo = tg.dataset.repo;
        if (tg.getAttribute("aria-expanded") === "true") { closedGroups.add(repo); openGroups.delete(repo); }
        else { openGroups.add(repo); closedGroups.delete(repo); }
        render();
        return;
      }
      const sm = e.target.closest("[data-action='show-more']");
      if (sm) { showMoreGroups.add(sm.dataset.repo); render(); }
    });

    $("#job-pager")?.addEventListener("click", (e) => {
      const b = e.target.closest("[data-page]");
      if (!b || b.disabled) return;
      const n = parseInt(b.dataset.page, 10);
      if (!isFinite(n) || n < 1 || n === page) return;
      page = n;
      render();
      const box = $("#job-rows");
      if (box) {
        box.scrollIntoView({
          behavior: window.matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth",
          block: "start",
        });
      }
    });

    refresh();
    handlers.status.push(debounce(refresh, 300));
    handlers.progress.push(debounce(renderSummary, 500));
  }

  // ------------------------------------------------------------------ settings

  function initSettings() {
    loadJobs().catch(() => {});
    const snippetBox = $("#client-snippet");
    if (snippetBox) {
      snippetBox.textContent =
        `${t("settings.snippetHf")}\n` +
        `export HF_ENDPOINT=${ORIGIN}\n\n` +
        `${t("settings.snippetOllama")}\n` +
        `ollama pull --insecure ${location.host}/<org>/<repo>:<quant>`;
    }

    // ---- section menu: click → scroll to section, scroll → active item, hash → selection.
    // "Server"/"Management" sections are not drawn for non-admins, so they are absent from the menu too.
    const menu = $("#settings-menu");
    if (menu) {
      const items = $$(".sm-item", menu);
      const sections = items.map((a) => document.getElementById(a.dataset.target)).filter(Boolean);
      const reduceMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
      const setActive = (id) => {
        for (const a of items) {
          const on = a.dataset.target === id;
          a.classList.toggle("on", on);
          if (on) a.setAttribute("aria-current", "true");
          else a.removeAttribute("aria-current");
        }
      };
      // Lock IntersectionObserver activation during programmatic scrolling.
      let lockUntil = 0;
      const goto = (id) => {
        const sec = document.getElementById(id);
        if (!sec) return;
        lockUntil = Date.now() + 800;
        sec.scrollIntoView({ behavior: reduceMotion ? "auto" : "smooth", block: "start" });
        history.replaceState(null, "", "#" + id);
        setActive(id);
      };
      menu.addEventListener("click", (e) => {
        const a = e.target.closest(".sm-item");
        if (!a) return;
        e.preventDefault();
        goto(a.dataset.target);
      });
      // On load, select the hash section; the browser already scrolled (via scroll-margin).
      const hash = location.hash.slice(1);
      if (hash && document.getElementById(hash)) setActive(hash);
      else if (sections[0]) setActive(sections[0].id);
      // Update the active item while scrolling: the first section entering the viewport band wins.
      const visible = new Set();
      const io = new IntersectionObserver((entries) => {
        if (Date.now() < lockUntil) return;
        for (const en of entries) {
          if (en.isIntersecting) visible.add(en.target.id);
          else visible.delete(en.target.id);
        }
        const cur = sections.find((s) => visible.has(s.id));
        if (cur) setActive(cur.id);
      }, { rootMargin: "-90px 0px -55% 0px" });
      for (const s of sections) io.observe(s);
      // A short section at the page end may never enter the band: when at the bottom, select the last item.
      window.addEventListener("scroll", () => {
        if (Date.now() < lockUntil) return;
        if (window.innerHeight + window.scrollY >= document.documentElement.scrollHeight - 4) {
          setActive(sections[sections.length - 1]?.id);
        }
      }, { passive: true });
    }

    const show = (id, ok, msg) => {
      const out = $(id);
      if (!out) return;
      out.classList.remove("hidden");
      out.innerHTML = `<span class="badge ${ok ? "done" : "failed"}">${esc(msg)}</span>`;
    };

    // ---- server sections (drawn for admins only; skip when the elements are absent)
    const syncBackend = () => {
      const smb = $("#backend").value === "smb";
      $("#smb-fields").style.display = smb ? "contents" : "none";
      // Suggested mount point for SMB: /mnt/nas, not the data folder.
      const p = $("#storage-path");
      if (smb && p.value.trim() === "./data") p.value = "/mnt/nas";
    };
    if ($("#backend")) {
      $("#backend").addEventListener("change", syncBackend);
      syncBackend();
    }
    $("#storage-form")?.addEventListener("submit", async (e) => {
      e.preventDefault();
      const apply = e.submitter?.id === "storage-apply";
      const body = {
        backend: $("#backend").value,
        host: $("#storage-path").value.trim(),
        nas_host: $("#nas-host")?.value.trim() || "",
        share: $("#nas-share")?.value.trim() || "",
        username: $("#nas-user")?.value.trim() || "",
        password: $("#nas-pass")?.value || "",
        apply,
      };
      const out = $("#storage-result");
      out.classList.remove("hidden");
      out.innerHTML = `<span class="muted">${esc(t("settings.testing"))}</span>`;
      try {
        const r = await postJSON("/dash/storage-test", body);
        out.innerHTML = `<span class="badge done">${esc(t("settings.accessible", { path: r.path || r.backend }))}</span>` +
          (r.note ? ` <span class="muted small">${esc(r.note)}</span>` : "") +
          (r.applied ? ` <span class="badge done">${esc(t("settings.savedRestart"))}</span>` : "") +
          (r.fstab ? `<div style="margin-top:8px"><div class="muted small">${esc(t("settings.permanentMount"))}</div>` +
            `<div class="snippet-wrap"><pre class="snippet">${esc(r.fstab)}</pre>` +
            `<button class="btn small copy" data-action="copy" data-text="${esc(r.fstab)}">${esc(t("common.copy"))}</button></div></div>` : "");
      } catch (err) {
        out.innerHTML = `<span class="badge failed">${esc(err.message)}</span>`;
      }
    });

    $("#upstream-form")?.addEventListener("submit", async (e) => {
      e.preventDefault();
      const upstream = { endpoint: $("#hf-endpoint").value.trim(), proxy: $("#hf-proxy").value.trim() };
      const tok = $("#hf-token").value;
      if (tok) upstream.token = tok;
      try {
        await postJSON("/dash/settings", { upstream });
        $("#hf-token").value = "";
        show("#upstream-result", true, t("settings.savedTakesEffect"));
      } catch (err) {
        show("#upstream-result", false, err.message);
      }
    });

    let me = { admin: false, username: "" };
    api("/dash/me").then((r) => { me = r; }).catch(() => {});

    api("/dash/settings")
      .then((r) => {
        const sel = $("#client-auth-mode");
        if (sel && r.auth?.mode) {
          sel.value = r.auth.mode;
          sel.dataset.prev = r.auth.mode;
        }
      })
      .catch(() => {});

    $("#password-form").addEventListener("submit", async (e) => {
      e.preventDefault();
      const cur = $("#pw-current").value;
      const nw = $("#pw-new").value;
      const nw2 = $("#pw-new2").value;
      if (nw.length < 8) return show("#password-result", false, t("settings.pwShort"));
      if (nw !== nw2) return show("#password-result", false, t("settings.pwMismatch"));
      try {
        await postJSON("/dash/account/password", { current: cur, new: nw });
        $("#pw-current").value = $("#pw-new").value = $("#pw-new2").value = "";
        show("#password-result", true, t("settings.pwChanged"));
      } catch (err) {
        show("#password-result", false, err.message);
      }
    });

    // ---------------------------------------------------------------- tokens
    // Row list inside the panel: name + badge, prefix/expiry/last used below.
    const tokenRow = (tok) => {
      const exp = tok.expires_at ? new Date(tok.expires_at * 1000).toLocaleDateString(LOCALE()) : t("tokens.noExpiry");
      const used = tok.last_used ? new Date(tok.last_used * 1000).toLocaleString(LOCALE()) : t("tokens.neverUsed");
      return `<div class="row-item ${tok.revoked ? "is-off" : ""}">
  <div class="row-main">
    <div class="row-title"><b>${esc(tok.name)}</b>${tok.revoked ? ` <span class="badge failed">${esc(t("tokens.revoked"))}</span>` : ""}</div>
    <div class="row-meta"><code>${esc(tok.prefix)}…</code> · ${esc(exp)} · ${esc(used)}</div>
  </div>
  <div class="row-actions">${tok.revoked ? "" : `<button class="btn small ghost danger" data-token-revoke="${esc(tok.id)}">${esc(t("tokens.revoke"))}</button>`}</div>
</div>`;
    };
    const loadTokens = async () => {
      const box = $("#token-list");
      if (!box) return;
      try {
        const r = await api("/dash/account/tokens");
        const rows = (r.tokens || []).map(tokenRow).join("");
        box.innerHTML = rows || `<div class="empty">${esc(t("tokens.empty"))}</div>`;
        box.removeAttribute("aria-busy");
      } catch (err) {
        box.innerHTML = `<p class="muted small">${esc(err.message)}</p>`;
        box.removeAttribute("aria-busy");
      }
    };
    loadTokens();

    $("#token-form")?.addEventListener("submit", async (e) => {
      e.preventDefault();
      const name = $("#token-name").value.trim();
      const days = parseInt($("#token-days").value, 10) || 0;
      try {
        const r = await postJSON("/dash/account/tokens", { name, days });
        $("#token-name").value = "";
        const out = $("#token-new");
        out.classList.remove("hidden");
        out.innerHTML = `<div class="snippet-wrap"><pre class="snippet">${esc(r.token)}</pre>
          <button class="btn small copy" data-action="copy" data-text="${esc(r.token)}">${esc(t("common.copy"))}</button></div>
          <p class="muted small">${esc(t("tokens.onceNote"))}</p>
          <pre class="snippet">export HF_TOKEN=${esc(r.token)}
${esc(t("tokens.ollamaComment"))}</pre>`;
        loadTokens();
      } catch (err) {
        show("#token-new", false, err.message);
      }
    });

    $("#token-list")?.addEventListener("click", async (e) => {
      const btn = e.target.closest("[data-token-revoke]");
      if (!btn) return;
      if (!confirm(t("tokens.revokeConfirm"))) return;
      btn.disabled = true;
      try {
        await postJSON(`/dash/account/tokens/${btn.dataset.tokenRevoke}/revoke`);
        toast(t("tokens.revokedToast"), "ok");
        loadTokens();
      } catch (err) {
        toast(t("tokens.revokeErr", { msg: err.message }), "err");
        btn.disabled = false;
      }
    });

    // ---------------------------------------------------------------- users
    // Row list inside the panel: name + role/disabled badges, creation date below.
    const userRow = (u) => `<div class="row-item ${u.disabled ? "is-off" : ""}">
  <div class="row-main">
    <div class="row-title"><b>${esc(u.username)}</b>${u.role === "admin" ? ` <span class="badge done">${esc(t("me.admin"))}</span>` : ` <span class="badge">${esc(t("users.user"))}</span>`}${u.disabled ? ` <span class="badge hiddenb">${esc(t("users.disabled"))}</span>` : ""}</div>
    <div class="row-meta">${esc(t("users.created", { date: new Date(u.created_at * 1000).toLocaleDateString(LOCALE()) }))}</div>
  </div>
  <div class="row-actions">
    <button class="btn small" data-user-pass="${esc(u.id)}">${esc(t("users.resetPass"))}</button>
    <button class="btn small" data-user-role="${esc(u.id)}" data-role="${u.role === "admin" ? "user" : "admin"}">${esc(u.role === "admin" ? t("users.takeAway") : t("users.makeAdmin"))}</button>
    <button class="btn small" data-user-toggle="${esc(u.id)}" data-disabled="${u.disabled ? 0 : 1}">${esc(u.disabled ? t("users.enable") : t("users.disable"))}</button>
    <button class="btn small ghost danger" data-user-delete="${esc(u.id)}">${esc(t("common.delete"))}</button>
  </div>
</div>`;
    const loadUsers = async () => {
      const box = $("#user-list");
      if (!box) return;
      try {
        const r = await api("/dash/users");
        const rows = (r.users || []).map(userRow).join("");
        box.innerHTML = rows || `<div class="empty">${esc(t("users.empty"))}</div>`;
        box.removeAttribute("aria-busy");
      } catch (err) {
        box.innerHTML = `<p class="muted small">${esc(err.message)}</p>`;
        box.removeAttribute("aria-busy");
      }
    };
    if ($("#user-list")) loadUsers();

    $("#user-form")?.addEventListener("submit", async (e) => {
      e.preventDefault();
      try {
        await postJSON("/dash/users", {
          username: $("#nu-name").value.trim(),
          password: $("#nu-pass").value,
          role: $("#nu-role").value,
        });
        $("#nu-name").value = $("#nu-pass").value = "";
        show("#user-result", true, t("users.added"));
        loadUsers();
      } catch (err) {
        show("#user-result", false, err.message);
      }
    });

    $("#user-list")?.addEventListener("click", async (e) => {
      const b = e.target.closest("button");
      if (!b) return;
      try {
        if (b.dataset.userPass) {
          const pw = prompt(t("users.pwPrompt"));
          if (!pw) return;
          await postJSON(`/dash/users/${b.dataset.userPass}`, { password: pw });
          toast(t("users.pwReset"), "ok");
        } else if (b.dataset.userRole) {
          await postJSON(`/dash/users/${b.dataset.userRole}`, { role: b.dataset.role });
          toast(t("users.roleUpdated"), "ok");
        } else if (b.dataset.userToggle) {
          await postJSON(`/dash/users/${b.dataset.userToggle}`, { disabled: b.dataset.disabled === "1" });
          toast(t("users.statusUpdated"), "ok");
        } else if (b.dataset.userDelete) {
          if (!confirm(t("users.deleteConfirm"))) return;
          await postJSON(`/dash/users/${b.dataset.userDelete}/delete`);
          toast(t("users.deleted"), "ok");
        } else return;
        loadUsers();
      } catch (err) {
        toast(t("err.prefix", { msg: err.message }), "err");
      }
    });

    $("#client-auth-mode")?.addEventListener("change", async (e) => {
      const sel = e.target;
      const prev = sel.dataset.prev || "off";
      try {
        await postJSON("/dash/settings", { auth: { mode: sel.value } });
        sel.dataset.prev = sel.value;
        show("#client-auth-result", true,
          sel.value === "off" ? t("access.off")
          : sel.value === "lan" ? t("access.lan")
          : t("access.all"));
      } catch (err) {
        sel.value = prev;
        show("#client-auth-result", false, err.message);
      }
    });

    $("#btn-prune-settings")?.addEventListener("click", (e) => {
      if (confirm(t("prune.confirm"))) pruneNow(e.currentTarget);
    });
    const nb = $("#btn-notify");
    if (nb) {
      const sync = () => {
        nb.textContent = !("Notification" in window) ? t("notify.none")
          : Notification.permission === "granted" ? t("notify.on")
          : Notification.permission === "denied" ? t("notify.blocked")
          : t("notify.ask");
        nb.disabled = !("Notification" in window) || Notification.permission === "granted";
      };
      nb.addEventListener("click", async () => { try { await Notification.requestPermission(); } catch {} sync(); });
      sync();
    }

    $("#jobs-form")?.addEventListener("submit", async (e) => {
      e.preventDefault();
      try {
        await postJSON("/dash/settings", {
          jobs: {
            concurrency: parseInt($("#concurrency").value, 10),
            segments: parseInt($("#segments").value, 10),
          },
        });
        show("#jobs-result", true, t("settings.savedTakesEffect"));
      } catch (err) {
        show("#jobs-result", false, err.message);
      }
    });
  }
  // Page boot goes LAST: if init were called before all the const/let definitions above
  // (KIND_ICONS, MAKER_NAMES…) are ready, a "before initialization" (TDZ) error would occur.
  if (page === "catalog") initCatalog();
  if (page === "models") initModels();
  if (page === "queue") initQueue();
  if (page === "settings") initSettings();
})();
