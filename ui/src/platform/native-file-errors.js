const MESSAGES = {
  fa: {
    size_or_total_limit: (name) => `حجم فایل یا مجموع پیوست‌ها از محدودیت مجاز بیشتر است${name ? `: ${name}` : "."}`,
    read_failed: (name) => `خواندن فایل انجام نشد${name ? `: ${name}` : "."}`,
    drop_read_failed: () => "خواندن فایل رهاشده انجام نشد.",
    dialog_failed: () => "پنجره انتخاب فایل باز نشد.",
    file_count_limit: () => "حداکثر ۵ فایل را می‌توان پیوست کرد.",
    unsupported_type: (name) => `نوع فایل پشتیبانی نمی‌شود${name ? `: ${name}` : "."}`
  },
  en: {
    size_or_total_limit: (name) => `File exceeds the attachment size limit${name ? `: ${name}` : "."}`,
    read_failed: (name) => `Could not read file${name ? `: ${name}` : "."}`,
    drop_read_failed: () => "Could not read the dropped file.",
    dialog_failed: () => "The native file picker could not be opened.",
    file_count_limit: () => "You can attach up to 5 files.",
    unsupported_type: (name) => `Unsupported file type${name ? `: ${name}` : "."}`
  }
};

export function formatNativeFileError(detail, locale = "fa") {
  const messages = locale === "fa" ? MESSAGES.fa : MESSAGES.en;
  const reason = String(detail?.reason || "");
  const name = String(detail?.name || "");
  const formatter = Object.prototype.hasOwnProperty.call(messages, reason) ? messages[reason] : null;
  return (typeof formatter === "function" ? formatter(name) : "") || (locale === "fa"
    ? "خطا در دریافت فایل از سیستم."
    : "Could not receive the file from the operating system.");
}
