//! Typed refusals of the safe-network policy. `user_message()` is Persian and safe to show to the
//! user and to the model; it never contains a secret, a local path or a raw remote string
//! (content types are sanitized before they are stored).
use kira_core::boundary::IntoEnvelope;
use std::fmt;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GuardError {
    EmptyUrl,
    SchemeNotAllowed,
    InvalidUrl,
    UserInfoInUrl,
    MissingHost,
    PortNotAllowed(u16),
    InternalHost,
    PrivateAddress,
    NameNotFound(String),
    FilteredByNetwork,
    DnsPointsInternal,
    PeerBlocked,
    EmptyQuery,
    SecretInQuery,
    QueryEmptyAfterMasking,
    SecretInUrl,
    PrivateDataInUrl,
    TooManyRedirects(usize),
    RedirectLoop,
    DeadlineExceeded,
    Cancelled,
    Timeout,
    Tls,
    Connect,
    BodyInterrupted,
    WorkerLimit,
    HttpStatus(u16),
    ContentTypeRejected(String),
    ProvenanceDenied,
    /// A compiled policy table was unavailable; every outbound request fails closed.
    PolicyUnavailable,
}

impl GuardError {
    pub fn user_message(&self) -> String {
        match self {
            Self::EmptyUrl => "آدرس خالی است.".into(),
            Self::SchemeNotAllowed => "فقط آدرس http/https مجاز است.".into(),
            Self::InvalidUrl => "آدرس نامعتبر است.".into(),
            Self::UserInfoInUrl => "آدرس شامل نام کاربری/رمز است؛ برای امنیت رد شد.".into(),
            Self::MissingHost => "آدرس میزبان ندارد.".into(),
            Self::PortNotAllowed(p) => format!("پورت {p} مجاز نیست (فقط پورت‌های معمول وب)."),
            Self::InternalHost => "دسترسی به localhost و شبکه‌ی داخلی ممنوع است.".into(),
            Self::PrivateAddress => "دسترسی به آدرس‌های محلی/خصوصی (IP داخلی) ممنوع است.".into(),
            Self::NameNotFound(h) => format!("نام سایت پیدا نشد ({h})."),
            Self::FilteredByNetwork => "این سایت در شبکه‌ی تو فیلتر است (DNS آدرس مسدودسازی داد)؛ با فیلترشکن/پروکسی امتحان کن.".into(),
            Self::DnsPointsInternal => "نام این سایت به آدرس داخلی/محلی اشاره می‌کند؛ برای امنیت رد شد (SSRF).".into(),
            Self::PeerBlocked => "اتصال به آدرس داخلی/محلی رد شد (SSRF).".into(),
            Self::EmptyQuery => "عبارت جست‌وجو خالی است.".into(),
            Self::SecretInQuery => "عبارت جست‌وجو شبیه کلید API/رمز بود و به وب فرستاده نشد.".into(),
            Self::QueryEmptyAfterMasking => "بعد از حذف اطلاعات خصوصی چیزی برای جست‌وجو نماند.".into(),
            Self::SecretInUrl => "آدرس شامل کلید/توکن/رمز بود و برای جلوگیری از نشت اطلاعات باز نشد.".into(),
            Self::PrivateDataInUrl => "آدرس شامل مسیر فایل یا ایمیل خصوصی بود و باز نشد.".into(),
            Self::TooManyRedirects(n) => format!("تعداد Redirect بیشتر از {n} شد."),
            Self::RedirectLoop => "زنجیره‌ی Redirect حلقه شد.".into(),
            Self::DeadlineExceeded => "مهلت کل دریافت صفحه تمام شد.".into(),
            Self::Cancelled => "دریافت صفحه لغو شد.".into(),
            Self::Timeout => "مهلت پاسخ سایت تمام شد.".into(),
            Self::Tls => "گواهی امنیتی (HTTPS) سایت معتبر نبود.".into(),
            Self::Connect => "اتصال به سایت برقرار نشد.".into(),
            Self::BodyInterrupted => "دریافت صفحه نیمه‌کاره قطع شد.".into(),
            Self::WorkerLimit => "ظرفیت دریافت هم‌زمان وب پر است؛ پس از آزادشدن ظرفیت دوباره تلاش کن.".into(),
            Self::HttpStatus(s) => format!("صفحه در دسترس نیست (HTTP {s}: {}).", status_hint(*s)),
            Self::ContentTypeRejected(t) => format!("نوع فایل ({t}) متن/وب/PDF نیست؛ دانلود یا اجرا نمی‌شود."),
            Self::ProvenanceDenied => "این آدرس نه در پیام کاربر بود و نه در نتایج جست‌وجوی همین تحقیق؛ برای امنیت باز نشد. اول با web_search پیدایش کن یا از کاربر بخواه آدرس را بنویسد.".into(),
            Self::PolicyUnavailable => "سیاست امنیتی وب در دسترس نبود؛ درخواست رد شد.".into(),
        }
    }
}

fn status_hint(status: u16) -> &'static str {
    match status {
        401 => "نیاز به ورود دارد",
        402 => "پولی است",
        403 => "دسترسی را رد کرد (ممکن است ربات‌ها را مسدود کند)",
        404 => "صفحه پیدا نشد",
        410 => "صفحه حذف شده",
        429 => "تعداد درخواست زیاد است",
        451 => "به دلایل قانونی در دسترس نیست",
        s if s >= 500 => "خطای سرور",
        _ => "خطا",
    }
}

/// Keeps only what a media type may legitimately contain so a hostile header cannot smuggle text
/// into a message that the model reads.
pub(crate) fn sanitize_content_type(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '+' | '.' | '-'))
        .take(80)
        .collect()
}

impl fmt::Display for GuardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.user_message())
    }
}

impl std::error::Error for GuardError {}

impl IntoEnvelope for GuardError {
    fn code(&self) -> &'static str {
        match self {
            Self::EmptyUrl
            | Self::SchemeNotAllowed
            | Self::InvalidUrl
            | Self::UserInfoInUrl
            | Self::MissingHost => "research.url_invalid",
            Self::PortNotAllowed(_)
            | Self::InternalHost
            | Self::PrivateAddress
            | Self::DnsPointsInternal
            | Self::PeerBlocked => "research.ssrf_blocked",
            Self::NameNotFound(_) => "research.name_not_found",
            Self::FilteredByNetwork => "research.network_filtered",
            Self::EmptyQuery | Self::QueryEmptyAfterMasking => "research.query_invalid",
            Self::SecretInQuery | Self::SecretInUrl | Self::PrivateDataInUrl => {
                "research.privacy_blocked"
            }
            Self::TooManyRedirects(_) | Self::RedirectLoop => "research.redirect_refused",
            Self::DeadlineExceeded | Self::Timeout => "research.timeout",
            Self::Cancelled => "research.cancelled",
            Self::Tls | Self::Connect | Self::BodyInterrupted => "research.transport",
            Self::WorkerLimit => "research.worker_limit",
            Self::HttpStatus(_) => "research.http_status",
            Self::ContentTypeRejected(_) => "research.content_rejected",
            Self::ProvenanceDenied => "research.provenance_denied",
            Self::PolicyUnavailable => "research.policy_unavailable",
        }
    }

    fn safe_message(&self) -> &'static str {
        match self.code() {
            "research.url_invalid" => "The address is not a valid public web address.",
            "research.ssrf_blocked" => "The address points at a local or internal network.",
            "research.name_not_found" => "The site name could not be resolved.",
            "research.network_filtered" => "The site is filtered on this network.",
            "research.query_invalid" => "The search text is not usable.",
            "research.privacy_blocked" => "The request carried private data and was not sent.",
            "research.redirect_refused" => "The redirect chain was refused.",
            "research.timeout" => "The web request timed out.",
            "research.cancelled" => "The web request was cancelled.",
            "research.transport" => "The web request failed in transport.",
            "research.worker_limit" => "The web fetch worker capacity is currently full.",
            "research.http_status" => "The site answered with an error status.",
            "research.content_rejected" => "The content type is not allowed.",
            "research.provenance_denied" => {
                "The address did not come from the user or this research."
            }
            _ => "The web safety policy was unavailable.",
        }
    }

    fn retryable(&self) -> bool {
        match self {
            Self::Timeout | Self::Connect | Self::BodyInterrupted => true,
            Self::HttpStatus(s) => *s == 429 || *s >= 500,
            _ => false,
        }
    }
}
