//! UI languages: EN (default) + TR.
//!
//! The language is chosen by the `cf_lang` cookie (`en` | `tr`); when the cookie is
//! missing or invalid, **en** is assumed. There is NO `Accept-Language` sniffing
//! (owner decision, 2026-12-12; see the DESIGN.md language section). The choice changes via the
//! EN/TR buttons in the top bar and on the login page: the client writes the cookie
//! and reloads the page (app.js / login.js).
//!
//! Every server-side string lives in the [`Msg`] enum. The `msgs!` macro generates
//! both languages from a single list; a key existing in one language but not the
//! other is impossible at compile time (parity guarantee). Parameterized messages
//! keep the `{}` template; call sites fill it via `format!(t(...), ..)`.

use axum::extract::FromRequestParts;
use axum::http::{header, HeaderValue};

/// Language cookie name.
pub const COOKIE: &str = "cf_lang";

/// UI language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    Tr,
}

impl Lang {
    /// `en` | `tr` — the `<html lang>` value and the cookie value.
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Tr => "tr",
        }
    }

    /// Locale used in JavaScript date formatting (`toLocaleString`).
    pub fn locale(self) -> &'static str {
        match self {
            Lang::En => "en-US",
            Lang::Tr => "tr-TR",
        }
    }

    /// `Cookie` header → language. Only `tr` is recognized; missing/invalid gives `en` (default).
    pub fn from_cookie_header(v: Option<&HeaderValue>) -> Lang {
        match v.and_then(|v| v.to_str().ok()) {
            Some(c) if cookie_value(c, COOKIE) == Some("tr") => Lang::Tr,
            _ => Lang::En,
        }
    }

    pub fn is_tr(self) -> bool {
        self == Lang::Tr
    }
}

/// Extracts a single value from the `Cookie` header (`a=b; cf_lang=tr; c=d`).
fn cookie_value<'a>(header: &'a str, name: &str) -> Option<&'a str> {
    for part in header.split(';') {
        if let Some((k, v)) = part.split_once('=') {
            if k.trim() == name {
                return Some(v.trim());
            }
        }
    }
    None
}

/// axum extractor: `Lang` is read from the request's `Cookie` header (never rejects).
impl<S: Send + Sync + 'static> FromRequestParts<S> for Lang {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        _: &S,
    ) -> Result<Self, Self::Rejection> {
        Ok(Lang::from_cookie_header(parts.headers.get(header::COOKIE)))
    }
}

/// Generates the `Msg` enum and both language mappings from a single list:
/// `Key => "english", "<turkish>",`
/// Parity is compiler-guaranteed: every `match` covers all variants.
macro_rules! msgs {
    ($($k:ident => $en:literal, $tr:literal),* $(,)?) => {
        /// All user-visible server-side strings.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Msg {
            $($k,)*
        }

        impl Msg {
            /// English text.
            pub fn en(self) -> &'static str {
                match self { $(Msg::$k => $en,)* }
            }

            /// Turkish text (the pre-i18n strings are preserved).
            pub fn tr(self) -> &'static str {
                match self { $(Msg::$k => $tr,)* }
            }

            /// All keys (parity/emptiness tests iterate over this).
            pub const ALL: &[Msg] = &[$(Msg::$k,)*];
        }
    };
}
msgs! {
    // ---- top bar / common
    BrandTag => "HF local mirror", "HF yerel ayna",
    NavCatalog => "Catalog", "Katalog",
    NavQueue => "Queue", "Kuyruk",
    NavUpdates => "Updates", "Güncelleme",
    NavSettings => "Settings", "Ayarlar",
    NavUpdatesTip => "Update available", "Güncelleme mevcut",
    ConnLive => "Live connection", "Canlı bağlantı",
    ThemeTip => "Change theme", "Tema değiştir",
    ThemeAria => "Dark/light theme", "Koyu/açık tema",
    SessionTip => "Session", "Oturum",
    LogOut => "Log out", "Çıkış",
    LangAria => "Language", "Dil",

    // ---- catalog
    HeroEyebrow => "Hugging Face local mirror", "Hugging Face yerel ayna",
    HeroH1 => "Add a model or dataset", "Model ya da dataset ekle",
    HeroSub => "Paste an HF link or <code>org/name</code>; CosmicFace keeps it for your network.", "HF linkini ya da <code>org/ad</code> yapıştır; gerisini CosmicFace ağın için saklar.",
    HeroInputAria => "Hugging Face link", "Hugging Face bağlantısı",
    Preview => "Preview", "Önizle",
    ExamplesAria => "Example repos", "Örnek repolar",
    StatsAria => "Library summary", "Depo özeti",
    StatStored => "In storage", "Depoda",
    StatStoredCap => "size stored on the server", "sunucuda saklanan boyut",
    StatFree => "Free space", "Boş alan",
    StatFreeCap => "disk ready for downloads", "indirmeye hazır disk",
    StatRepos => "Repos", "Repo",
    StatReposCap => "saved models and datasets", "kayıtlı model ve dataset",
    StatActive => "Active downloads", "Aktif indirme",
    StatActiveCap => "files downloading now", "şu an inen dosya",
    Repositories => "Repositories", "Depolar",
    RepoFilterPh => "Search: name, org, tag…", "Ara: ad, org, etiket…",
    RepoFilterAria => "Search repos", "Repo ara",
    KindAria => "Kind", "Tür",
    KindAll => "All", "Tümü",
    KindModels => "Models", "Modeller",
    KindDatasets => "Datasets", "Datasetler",
    CheckUpdates => "Check updates", "Güncellemeleri denetle",
    CheckUpdatesTip => "Check all repos for the latest version on HF", "Tüm depolarda HF'teki son sürümü denetle",
    Cleanup => "Clean up", "Temizlik",
    CleanupTip => "Clean up orphaned files", "Sahipsiz dosyaları temizle",
    RecentDownloads => "Recent downloads", "Son indirmeler",
    RecentSub => "The three newest jobs; all of them in the queue.", "En yeni üç iş; tümü kuyrukta.",
    FullQueue => "Full queue →", "Tüm kuyruk →",
    Close => "Close", "Kapat",

    // ---- catalog structure (2026-12-12): recent downloads, makers, all models
    RecentRepos => "Recently downloaded", "Son indirilenler",
    Makers => "Makers", "Üreticiler",
    AllModels => "All models", "Tüm modeller",
    BackToModels => "← All models", "← Tüm modeller",
    ModelsTitle => "All models", "Tüm modeller",
    SortAria => "Sort", "Sıralama",
    SortRecent => "Download date", "İndirme tarihi",
    SortName => "Name (A→Z)", "Ad (A→Z)",
    SortMaker => "Maker (A→Z)", "Üretici (A→Z)",
    PagerAria => "Pagination", "Sayfalama",

    // ---- queue
    QueueTitle => "Download queue", "İndirme kuyruğu",
    FilterActive => "Active", "Aktif",
    FilterDone => "Done", "Biten",
    FilterFailed => "Failed", "Hatalı",

    // ---- settings: left menu
    MenuAria => "Settings sections", "Ayar bölümleri",
    GroupAccount => "Account", "Hesap",
    GroupAccess => "Access", "Erişim",
    GroupServer => "Server", "Sunucu",
    GroupManage => "Management", "Yönetim",
    MenuAccount => "My account", "Hesabım",
    MenuTokens => "API tokens", "API tokenları",
    MenuClientAccess => "Client access", "İstemci erişimi",
    MenuClientSetup => "Client setup", "İstemci kurulumu",
    MenuStorage => "Storage", "Depolama",
    MenuHf => "Hugging Face", "Hugging Face",
    MenuDownloads => "Downloads", "İndirme",
    MenuUsers => "Users", "Kullanıcılar",
    MenuMaintenance => "Maintenance", "Bakım",

    // ---- settings: client access
    AccessTitle => "Client access", "İstemci erişimi",
    AccessDesc => "Token requirement mode on the <code>/api</code>, <code>/v2</code> and <code>resolve</code> endpoints.", "<code>/api</code>, <code>/v2</code> ve <code>resolve</code> uçlarında token zorunluluğu modu.",
    AccessLabel => "Client token", "İstemci tokenı",
    AccessHelp => "The choice is saved right away. In \"LAN open\" mode the real client IP is resolved from <code>X-Forwarded-For</code> behind a trusted proxy (<code>COSMICFACE_TRUSTED_PROXIES</code>).", "Seçim hemen kaydedilir. \"LAN serbest\" modda gerçek istemci IP'si, güvenilen proxy (<code>COSMICFACE_TRUSTED_PROXIES</code>) arkasında <code>X-Forwarded-For</code>'dan çözülür.",
    ModeOff => "Off — anyone can download", "Kapalı — herkes indirebilir",
    ModeLan => "Ask for a token from the internet only (LAN open)", "Yalnız internetten token iste (LAN serbest)",
    ModeAll => "Always ask for a token", "Her zaman token iste",

    // ---- settings: users
    UsersTitle => "Users", "Kullanıcılar",
    UsersDesc => "Create accounts, reset passwords, change roles or disable accounts; everyone manages their own password and tokens from their own page.", "Hesap açın, şifre sıfırlayın, rol değiştirin ya da hesabı kapatın; herkes kendi şifresini ve tokenlarını kendi sayfasından yönetir.",
    UsernameLabel => "Username", "Kullanıcı adı",
    UsernamePh => "e.g. ayse", "ör. ayse",
    PassLabel => "Password", "Şifre",
    PassHelp8 => "At least 8 characters.", "En az 8 karakter.",
    RoleLabel => "Role", "Rol",
    RoleUserOpt => "User — view, download, own tokens", "Kullanıcı — görüntüle, indir, kendi tokenları",
    RoleAdminOpt => "Admin — everything + user management", "Yönetici — her şey + kullanıcı yönetimi",
    AddUser => "Add user", "Kullanıcı ekle",

    // ---- settings: maintenance
    MaintTitle => "Maintenance", "Bakım",
    MaintDesc => "Cleans up orphaned files left on disk by deleted/cancelled downloads.", "Silinen/iptal edilen indirmelerin diskte bıraktığı sahipsiz dosyaları temizler.",
    NotifyBtn => "Browser notification", "Tarayıcı bildirimi",
    PruneBtn => "Delete orphaned files", "Sahipsiz dosyaları temizle",

    // ---- settings: storage
    StorageTitle => "Storage", "Depolama",
    StorageLocalKind => "Local folder: {}", "Yerel klasör: {}",
    StorageNasKind => "NAS: //{} → {}", "NAS: //{} → {}",
    HostPhLan => "192.168.x.x or nas.local", "192.168.x.x veya nas.local",
    SavedPh => "saved: {}", "kayıtlı: {}",
    BackendHelp => "Where your data is kept: a local folder or a NAS share on the network.", "Verilerin saklandığı yer: yerel klasör ya da ağdaki NAS paylaşımı.",
    BackendLocalOpt => "Local folder (or a mounted NAS share)", "Yerel klasör (ya da bağlı NAS paylaşımı)",
    BackendSmbOpt => "NAS share (SMB) — test and save", "NAS paylaşımı (SMB) — dene ve kaydet",
    StoragePathLabel => "Path / mount point", "Yol / bağlama noktası",
    NasHostLabel => "NAS host", "NAS host",
    NasHostHelp => "Leave it empty and the saved address is kept.", "Boş bırakırsanız kayıtlı adres korunur.",
    ShareLabel => "Share", "Paylaşım",
    NasUserLabel => "User", "Kullanıcı",
    NasUserHelp => "Leave it empty and the saved user is kept.", "Boş bırakırsanız kayıtlı kullanıcı korunur.",
    NasPassHelp => "Leave it empty and the saved password is kept.", "Boş bırakırsanız kayıtlı şifre korunur.",
    SavedChangePh => "saved (type to change)", "kayıtlı (değiştirmek için yaz)",
    TestConnection => "Test connection", "Bağlantıyı test et",
    TestAndSave => "Test and save", "Dene ve kaydet",
    StorageNote => "When running as a server, mounting the NAS in the system (fstab/systemd) is more durable; \"Test and save\" mounts it with <code>gio</code> using the user session.", "Sunucu olarak çalışırken NAS'ı sistemde bağlamak (fstab/systemd) daha dayanıklıdır; \"Dene ve kaydet\" kullanıcı oturumuyla <code>gio</code> ile bağlar.",

    // ---- settings: Hugging Face (upstream)
    UpstreamDesc => "Mirror address and access details; changes take effect when the server restarts.", "Ayna adresi ve erişim bilgileri; değişiklikler sunucu yeniden başlatılınca etkinleşir.",
    EndpointLabel => "Endpoint", "Endpoint",
    ProxyLabel => "Proxy", "Proxy",
    ProxyHelp => "Leave it empty and the saved proxy is kept.", "Boş bırakırsanız kayıtlı proxy korunur.",
    HfTokenLabel => "HF token", "HF token",
    HfTokenHelp => "May only be needed for gated repos.", "Yalnız gizli (gated) repolar için gerekebilir.",
    TokenPhSet => "saved (type to change)", "kayıtlı (değiştirmek için yaz)",
    TokenPhGated => "for gated repos", "gated repolar için",
    SaveBtn => "Save", "Kaydet",

    // ---- settings: downloads
    JobsTitle => "Downloads", "İndirme",
    JobsDesc => "Download concurrency and the number of partial connections.", "İndirmelerin eşzamanlılığı ve parçalı bağlantı sayısı.",
    ConcurrencyLabel => "Concurrent files", "Eşzamanlı dosya",
    ConcurrencyHelp => "Number of files downloading at once (1–8).", "Aynı anda inen dosya sayısı (1–8).",
    SegmentsLabel => "Connections per file", "Dosya başına bağlantı",
    SegmentsHelp => "Number of connections splitting a file (1–16).", "Bir dosyayı bölen bağlantı sayısı (1–16).",
    JobsNote => "Changes are written to the config file; they take effect when the server restarts.", "Değişiklikler yapılandırma dosyasına yazılır; sunucu yeniden başlatılınca etkinleşir.",

    // ---- settings: my account
    AccountTitle => "My account", "Hesabım",
    AccountDescPre => "Change your password. User:", "Şifrenizi değiştirin. Kullanıcı:",
    AccountRolePre => "role:", "rol:",
    RoleWordAdmin => "admin", "yönetici",
    RoleWordUser => "user", "kullanıcı",
    CurrentPassLabel => "Current password", "Mevcut şifre",
    NewPassLabel => "New password", "Yeni şifre",
    NewPass2Label => "New password (repeat)", "Yeni şifre (tekrar)",
    ChangePassBtn => "Change my password", "Şifremi değiştir",

    // ---- settings: API tokens
    TokensTitle => "API tokens", "API tokenları",
    TokensDesc => "Clients (Strata, Unsloth, huggingface_hub, Ollama) send these tokens in the <code>Authorization: Bearer …</code> header.", "İstemciler (Strata, Unsloth, huggingface_hub, Ollama) bu tokenları <code>Authorization: Bearer …</code> başlığıyla gönderir.",
    TokenNameLabel => "Name", "Ad",
    TokenNameHelp => "E.g. strata, laptop-ollama. A token is shown only once, when it is created; the server keeps only a summary.", "Ör. strata, laptop-ollama. Token yalnız üretildiği anda bir kez gösterilir; sunucuda yalnız özeti saklanır.",
    TokenDaysLabel => "Validity", "Geçerlilik",
    DaysNoExpiry => "No expiry", "Süresiz",
    Days30 => "30 days", "30 gün",
    Days90 => "90 days", "90 gün",
    Days365 => "1 year", "1 yıl",
    CreateTokenBtn => "Create token", "Token üret",

    // ---- settings: client setup
    ClientsTitle => "Client setup", "İstemci kurulumu",
    ClientsDesc => "To use CosmicFace instead of Hugging Face on machines in your network:", "Ağdaki makinelerde CosmicFace'i Hugging Face yerine kullanmak için:",

    // ---- login / first-time setup
    LoginTitle => "Sign in", "Giriş",
    LoginSub => "A Hugging Face mirror on your own network", "Kendi ağınızda Hugging Face aynası",
    LoginFailed => "Wrong username or password.", "Kullanıcı adı ya da şifre hatalı.",
    ClientsNote => "Clients (HF, Ollama) never ask for this password.", "İstemciler (HF, Ollama) bu şifreyi sormaz.",
    SetupTitle => "First-time setup", "İlk kurulum",
    SetupIntro => "Create the first admin account. The panel password is only for management; clients that download models (Hugging Face, Ollama) are not affected. You can require tokens for client access later, in Settings.", "İlk yönetici hesabını oluştur. Panel şifresi yalnız yönetim içindir; model indiren istemciler (Hugging Face, Ollama) etkilenmez. İstemci erişimini sonra Ayarlar'dan token zorunluluğuyla kapatabilirsin.",
    PassRepeatLabel => "Password (repeat)", "Şifre (tekrar)",
    CreateAdminBtn => "Create admin", "Yöneticiyi oluştur",
    SetupNameErr => "Username: 3–32 characters; use lowercase letters, digits, . _ -", "Kullanıcı adı 3–32 karakter; küçük harf, rakam, . _ - kullanın.",
    RemoteLanOnly => "First-time setup is only possible from the <b>local network (LAN)</b>.", "İlk kurulum yalnızca <b>yerel ağdan (LAN)</b> yapılabilir.",
    RemoteHint => "Instead of setting up over the internet, set the <code>COSMICFACE_ADMIN_PASSWORD</code> (or <code>COSMICFACE_ADMIN_PASSWORD_HASH</code>) environment variable on the server and restart it; the admin account is created that way.", "İnternetten kurulum yapmak yerine sunucuda <code>COSMICFACE_ADMIN_PASSWORD</code> (veya <code>COSMICFACE_ADMIN_PASSWORD_HASH</code>) ortam değişkenini ayarlayıp sunucuyu yeniden başlatın; yönetici hesabı böyle oluşturulur.",

    // ---- JSON API error/result strings
    ErrAdminOnly => "admin rights required for this action", "bu işlem için yönetici yetkisi gerekli",
    ErrSession => "session required", "oturum gerekli",
    ErrWrongPassword => "current password is wrong", "mevcut şifre hatalı",
    ErrTokenName => "token name must be 1–40 characters", "token adı 1–40 karakter olmalı",
    ErrUserRule => "username: 3–32 characters; use lowercase letters, digits, . _ -", "kullanıcı adı 3–32 karakter; küçük harf, rakam, . _ - kullanın",
    ErrPassShort => "password must be at least 8 characters", "şifre en az 8 karakter olmalı",
    ErrUserExists => "this username already exists", "bu kullanıcı adı zaten var",
    ErrLastAdminRemove => "the last admin cannot be removed", "son yönetici kaldırılamaz",
    ErrSelfDisable => "you cannot disable yourself", "kendinizi devre dışı bırakamazsınız",
    ErrSelfDelete => "you cannot delete your own account", "kendi hesabınızı silemezsiniz",
    ErrLastAdminDelete => "the last admin cannot be deleted", "son yönetici silinemez",
    ErrHfLink => "Could not parse the HF link: it must look like https://huggingface.co/{models|datasets}/{repo}", "HF linki çözümlenemedi: https://huggingface.co/{models|datasets}/{repo} biçiminde olmalı",
    ErrHfLinkShort => "Could not parse the HF link", "HF linki çözümlenemedi",
    ErrNoFilesMatch => "no files match the filter", "filtreye uyan dosya yok",
    ErrUpstream => "upstream error: {}", "upstream hatası: {}",
    ErrUpstreamPlain => "upstream error: {}", "upstream: {}",
    ErrTree => "could not load the file list: {}", "tree hatası: {}",
    ErrPathEmpty => "path is empty", "yol boş",
    ErrNasRequired => "NAS address (host) and share are required", "NAS adresi (host) ve paylaşım (share) gerekli",
    ErrUnknownBackend => "unknown backend", "bilinmeyen backend",
    ErrNotDir => "path is not a folder", "yol bir klasör değil",
    ErrNoDir => "folder does not exist or is not accessible (create it first / mount the NAS)", "klasör yok ya da erişilemiyor (önce oluşturun / NAS'ı bağlayın)",
    ErrUnwritable => "cannot write to folder: {}", "klasöre yazılamıyor: {}",
    ErrAuthMode => "invalid access mode (off|lan|all)", "geçersiz erişim modu (off|lan|all)",
    ErrNoFilesSpecified => "no files specified for deletion", "silinecek dosya belirtilmedi",
    ErrBadRev => "invalid version name", "geçersiz sürüm adı",
    ErrOllamaName => "ollama name may only contain a-z, 0-9, -, _, . (max 64)", "ollama adı yalnız a-z, 0-9, -, _, . içerebilir (en fazla 64)",
    ErrPinned => "repo is pinned; unpin it first", "repo sabitlenmiş; önce kilidi açın",
    ErrCheckFailed => "check failed: {}", "denetim başarısız: {}",
    ErrNoNewVersion => "no new version found", "yeni sürüm bulunamadı",
    ErrBadRevName => "invalid revision name", "geçersiz revizyon adı",
    ErrUpToDate => "already up to date", "zaten güncel",
    ErrTreeFetch => "could not fetch the new version's file list: {}", "yeni sürüm listesi alınamadı: {}",
    ErrConfirmRepo => "type the repo name to confirm: {}", "onay için repo adını yazın: {}",
    ErrCrossOrigin => "cross-origin request rejected", "çapraz köken isteği reddedildi",
    NoteMountUsed => "using the existing network mount ({})", "mevcut ağ bağlaması kullanılıyor ({})",
    NoteGioMounted => "mounted with gio: {}", "gio ile bağlandı: {}",
    ErrGioFail => "{}. Permanent fix: mount the share in the system (fstab):\n{}", "{}. Kalıcı çözüm: paylaşımı sistemde bağlayın (fstab):\n{}",
    ErrLocalDir => "{} is a local folder, not a network mount. Mount the NAS in the system (fstab/systemd), or give an empty mount point and try with gio:\n{}", "{} yerel bir klasör, ağ bağlaması değil. NAS'ı sistemde bağlayın (fstab/systemd) ya da boş bir bağlama noktası verip gio ile deneyin:\n{}",
}

/// Translation: the text of message `m` in language `l`.
pub fn t(m: Msg, l: Lang) -> &'static str {
    match l {
        Lang::En => m.en(),
        Lang::Tr => m.tr(),
    }
}

/// Fills the first `{}` slot of the template with `a` (needed because a `format!`
/// template must be a literal; parameterized messages are built here).
pub fn fmt1(m: Msg, l: Lang, a: impl std::fmt::Display) -> String {
    t(m, l).replacen("{}", &a.to_string(), 1)
}

/// Fills the two `{}` slots of the template in order.
pub fn fmt2(m: Msg, l: Lang, a: impl std::fmt::Display, b: impl std::fmt::Display) -> String {
    t(m, l)
        .replacen("{}", &a.to_string(), 1)
        .replacen("{}", &b.to_string(), 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hv(s: &str) -> HeaderValue {
        HeaderValue::from_str(s).unwrap()
    }

    /// Default EN when the cookie is missing/invalid; only `cf_lang=tr` gives TR.
    #[test]
    fn lang_from_cookie_default_en() {
        assert_eq!(Lang::from_cookie_header(None), Lang::En);
        assert_eq!(Lang::from_cookie_header(Some(&hv("cf_session=abc"))), Lang::En);
        assert_eq!(Lang::from_cookie_header(Some(&hv("cf_lang=de"))), Lang::En);
        assert_eq!(Lang::from_cookie_header(Some(&hv("cf_lang="))), Lang::En);
        assert_eq!(Lang::from_cookie_header(Some(&hv("a=1; cf_lang=tr; b=2"))), Lang::Tr);
        assert_eq!(Lang::from_cookie_header(Some(&hv("cf_lang=tr"))), Lang::Tr);
    }

    /// Parity: every key is non-empty in both languages (the compiler already
    /// forces the match; this test also verifies the values are there).
    #[test]
    fn every_key_has_both_languages() {
        for m in Msg::ALL {
            let en = t(*m, Lang::En);
            let tr = t(*m, Lang::Tr);
            assert!(!en.is_empty(), "EN empty: {:?}", m);
            assert!(!tr.is_empty(), "TR empty: {:?}", m);
        }
    }

    /// TR texts must stay identical to the pre-i18n UI strings (sample).
    #[test]
    fn tr_strings_unchanged_sample() {
        assert_eq!(t(Msg::NavCatalog, Lang::Tr), "Katalog");
        assert_eq!(t(Msg::NavQueue, Lang::Tr), "Kuyruk");
        assert_eq!(t(Msg::NavSettings, Lang::Tr), "Ayarlar");
        assert_eq!(t(Msg::LogOut, Lang::Tr), "Çıkış");
        assert_eq!(t(Msg::ErrWrongPassword, Lang::Tr), "mevcut şifre hatalı");
        assert_eq!(t(Msg::LoginFailed, Lang::Tr), "Kullanıcı adı ya da şifre hatalı.");
    }

    /// EN translations are not empty copies of TR (sample).
    #[test]
    fn en_strings_translated_sample() {
        assert_eq!(t(Msg::NavCatalog, Lang::En), "Catalog");
        assert_eq!(t(Msg::LogOut, Lang::En), "Log out");
        assert_eq!(t(Msg::ErrWrongPassword, Lang::En), "current password is wrong");
        assert_eq!(t(Msg::HeroH1, Lang::En), "Add a model or dataset");
    }

    /// Keys that stay identical in both languages on purpose (like `Code`);
    /// same values keep the parity test intact.
    #[test]
    fn identical_by_design() {
        assert_eq!(t(Msg::MenuHf, Lang::En), t(Msg::MenuHf, Lang::Tr));
        assert_eq!(t(Msg::EndpointLabel, Lang::En), t(Msg::EndpointLabel, Lang::Tr));
    }

    /// In the app.js `I18N` dictionary the EN/TR key sets must match exactly.
    /// Key = a quoted label immediately followed by `:` (dot/kebab-case names).
    #[test]
    fn js_i18n_dict_parity() {
        let js = crate::assets::JS;
        let start = js.find("I18N-DICT-START").expect("I18N-DICT-START marker missing");
        let end = js.find("I18N-DICT-END").expect("I18N-DICT-END marker missing");
        let region = &js[start..end];
        let en_at = region.find("en: {").expect("no en dictionary") + "en: {".len();
        let tr_at = region.find("tr: {").expect("no tr dictionary");
        let en = dict_keys(&region[en_at..tr_at]);
        let tr = dict_keys(&region[tr_at + "tr: {".len()..]);
        assert!(en.len() > 50 && en.len() == tr.len(), "suspicious key count: en={} tr={}", en.len(), tr.len());
        let only_en: Vec<_> = en.difference(&tr).collect();
        let only_tr: Vec<_> = tr.difference(&en).collect();
        assert!(only_en.is_empty() && only_tr.is_empty(), "no parity — EN only: {:?} — TR only: {:?}", only_en, only_tr);
    }

    fn dict_keys(s: &str) -> std::collections::HashSet<String> {
        let b = s.as_bytes();
        let mut out = std::collections::HashSet::new();
        let mut i = 0;
        while i < b.len() {
            if b[i] != b'"' {
                i += 1;
                continue;
            }
            // Quoted string: skip escapes, advance to the closing quote.
            let mut j = i + 1;
            let mut val = String::new();
            while j < b.len() && b[j] != b'"' {
                if b[j] == b'\\' && j + 1 < b.len() {
                    j += 1;
                }
                val.push(b[j] as char);
                j += 1;
            }
            if j < b.len() {
                let mut k = j + 1;
                while k < b.len() && matches!(b[k], b' ' | b'\n' | b'\r' | b'\t') {
                    k += 1;
                }
                // If immediately followed by `:` and it looks like a label → key.
                if k < b.len()
                    && b[k] == b':'
                    && !val.is_empty()
                    && val.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
                {
                    out.insert(val);
                }
            }
            i = j + 1;
        }
        out
    }
}
