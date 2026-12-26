// Hover help for buttons and options: [English name, Persian name, English help, Persian help].
// Controls are matched by their visible or accessible name, so pages need no extra markup.
const HELP = `
Home|خانه|Overview and quick actions|نمای کلی و میان‌برها
Chat|گفتگو|Talk with the active character|گفتگو با شخصیت فعال
Library|کتابخانه|Screenshots and images|اسکرین‌شات‌ها و تصویرها
Voice|صدا|Microphone, speaker and voice settings|تنظیم میکروفن، بلندگو و صدا
Settings|تنظیمات|Configure AOne|تنظیم رفتار و ظاهر ای‌وان
AOne|ای‌وان|Switch to AOne|رفتن به گفتگو با AOne
Ren|رن|Switch to Ren|رفتن به گفتگو با Ren
Mika|میکا|Switch to Mika|رفتن به گفتگو با Mika
Language|زبان|Language of the app|زبان برنامه
English||Show the app in English|نمایش برنامه به انگلیسی
فارسی||Show the app in Persian|نمایش برنامه به فارسی
Text size|اندازه متن|How large the text is|بزرگی نوشته‌های برنامه
100%||Normal text size|اندازه معمولی
110%||Slightly larger text|کمی بزرگ‌تر
125%||Large text|بزرگ
150%||Largest text|خیلی بزرگ
Minimize|کمینه|Shrink the window to the taskbar|کوچک‌کردن پنجره
Close|بستن|Close the window|بستن پنجره
Dismiss message|بستن پیام|Hide this message|پنهان‌کردن این پیام
Dismiss|بستن|Hide this message|پنهان‌کردن این پیام
Try again|تلاش دوباره|Run the failed step again|انجام دوباره کار ناموفق
New chat|گفتگوی تازه|Start an empty conversation|شروع یک گفتگوی خالی
Search conversations|جستجوی گفتگوها|Find a past conversation|پیدا کردن گفتگوهای قبلی
Search|جستجو|Search in messages|جستجو در پیام‌ها
Filter by sender|فیلتر فرستنده|Show messages from one side only|نمایش پیام‌های یک طرف
Conversation options|گزینه‌های گفتگو|Rename, copy, archive or delete|تغییر نام، کپی، بایگانی یا حذف
Rename|تغییر نام|Give this conversation a new name|نام تازه برای این گفتگو
Copy transcript|کپی متن گفتگو|Copy the whole conversation|کپی کل گفتگو
Send|ارسال|Send your message|فرستادن پیام
Stop|توقف|Stop the reply being written|متوقف‌کردن پاسخ
Attach files|افزودن پیوست|Add up to 5 files to the message|تا ۵ فایل همراه پیام
Remove attachment|حذف پیوست|Take this file off the message|برداشتن این فایل
Take screenshot|گرفتن اسکرین‌شات|Capture your screen|عکس گرفتن از صفحه
Copy|کپی|Copy this message|کپی این پیام
Edit turn|ویرایش نوبت|Change your message and resend|اصلاح پیام و ارسال دوباره
Regenerate|تولید دوباره|Ask for another answer|گرفتن پاسخ دیگر
Read aloud|خواندن با صدا|Speak this message|خواندن پیام با صدا
Toggle companion|نمایش / مخفی‌کردن شخصیت|Show or hide the desktop companion|نمایش یا پنهان‌کردن همراه روی دسکتاپ
Show floating companion|نمایش همراه شناور|Show the companion on the desktop|آوردن همراه روی دسکتاپ
Hide to System Tray|مخفی‌کردن در System Tray|Keep running near the clock|ادامه اجرا کنار ساعت ویندوز
Eye Vision||Let AOne see your screen and talk|ای‌وان صفحه را ببیند و درباره‌اش حرف بزند
Turn Eye Vision off|خاموش کردن Eye Vision|Stop screen viewing|قطع دیدن صفحه
Eye Vision: see, talk and read|Eye Vision: ببیند، حرف بزند و بخواند|Let AOne see your screen and talk|ای‌وان صفحه را ببیند و درباره‌اش حرف بزند
Start live conversation (Gemini Live)|شروع مکالمه‌ی زنده (Gemini Live)|Talk by voice in real time|گفتگوی صوتی زنده
End live conversation|پایان مکالمه‌ی زنده|Hang up the live conversation|پایان گفتگوی صوتی
Read replies aloud with TTS|خواندن خودکار پاسخ‌ها با TTS|Speak every reply automatically|همه پاسخ‌ها با صدا خوانده شوند
Appearance|ظاهر|Window behaviour and look|رفتار و ظاهر پنجره
Assistant & AI|دستیار و هوش مصنوعی|How the assistant answers|شیوه پاسخ دادن دستیار
Characters|شخصیت‌ها|Profiles and behaviour of characters|پروفایل و رفتار شخصیت‌ها
Keys|کلیدها|API keys and models|کلیدهای API و مدل‌ها
Eye & Vision|چشم و بینایی|What AOne may see|چیزهایی که ای‌وان می‌تواند ببیند
Skills|مهارت‌ها|Abilities and connected tools|توانایی‌ها و ابزارهای متصل
Help / About|راهنما و درباره|Error log and updates|لاگ خطاها و به‌روزرسانی‌ها
start with windows|اجرا با ویندوز|Open AOne when Windows starts|ای‌وان با روشن شدن ویندوز باز شود
Always on top|همیشه روی پنجره‌ها|Keep the window above others|پنجره روی بقیه بماند
Minimize to tray|کوچک‌سازی در System Tray|Minimizing hides it near the clock|با کمینه‌کردن کنار ساعت برود
Close to tray|بستن به System Tray|Closing keeps it running|با بستن، برنامه در پس‌زمینه بماند
Response temperature|خلاقیت پاسخ|Higher is more creative, lower more precise|بیشتر: خلاق‌تر، کمتر: دقیق‌تر
Web search|جست‌وجوی وب|Allow searching the internet|اجازه جستجو در اینترنت
Image search|جست‌وجوی تصویر|Allow searching for pictures|اجازه جستجوی تصویر
character initiative|ابتکار شخصیت|The character may start talking|شخصیت خودش سر صحبت را باز کند
game commentary|گزارش بازی|Comments while you play|هنگام بازی نظر بدهد
desktop vision allowlist|برنامه‌های مجاز|Only these may be seen|فقط این‌ها دیده می‌شوند
desktop vision blocklist|برنامه‌های ممنوع|These are never seen|این‌ها هرگز دیده نمی‌شوند
Monitor|مانیتور|Which screen AOne looks at|ای‌وان کدام صفحه را ببیند
Start screen sharing|شروع اشتراک صفحه|Send your screen to Gemini Live|فرستادن تصویر صفحه به Gemini Live
Stop sharing|توقف اشتراک|Stop sending your screen|قطع ارسال تصویر صفحه
Add allow rule|افزودن قانون|Allow one app, window or folder|مجازکردن یک برنامه، پنجره یا مسیر
tools mode|حالت ابزارها|When AOne may use tools|ای‌وان کی از ابزارها استفاده کند
tools allowed paths|مسیرهای مجاز ابزارها|Folders tools may access|پوشه‌هایی که ابزارها می‌بینند
agent planning|برنامه‌ریزی عامل|Plan multi-step tasks first|قبل از کار چندمرحله‌ای برنامه بچیند
Connectors|اتصال‌ها|External services for AOne|سرویس‌های بیرونی متصل به ای‌وان
New character|شخصیت جدید|Make your own character|ساختن شخصیت تازه
Create character|ساخت شخصیت|Save the new character|ثبت شخصیت تازه
Select profile|انتخاب پروفایل|Choose a character to edit|شخصیتی که ویرایش می‌کنی
Save profile|ذخیره پروفایل|Save these changes|ذخیره تغییرات
Set active|فعال‌کردن شخصیت|Use this character now|استفاده از این شخصیت
Delete…|حذف...|Remove after confirmation|حذف پس از تأیید
Uninstall…|حذف...|Remove this after confirmation|حذف پس از تأیید
Confirm delete|تأیید حذف|Delete for good|حذف قطعی
Cancel|لغو|Leave without changing anything|انصراف بدون تغییر
Keep|انصراف|Do not delete|حذف نشود
Refresh|بازخوانی|Load the latest information|گرفتن اطلاعات تازه
Refresh|به‌روزرسانی|Load the latest information|گرفتن اطلاعات تازه
Enabled for this character|فعال برای این شخصیت|This character may use it|این شخصیت می‌تواند استفاده کند
Load|بارگذاری|Read the saved value|خواندن مقدار ذخیره‌شده
Save voice|ذخیره صدا|Save this character's voice|ذخیره صدای شخصیت
Add|افزودن|Add to the list|اضافه به فهرست
Remove|حذف|Take off the list|برداشتن از فهرست
Save structure|ذخیره ساختار|Save the edited list|ذخیره فهرست ویرایش‌شده
Clear input|پاک‌کردن ورودی|Empty this field|خالی‌کردن فیلد
Apply|اعمال|Put the change into effect|اعمال تغییر
Import|ورودی|Load settings from a file|خواندن تنظیمات از فایل
Export|خروجی|Save settings to a file|ذخیره تنظیمات در فایل
Reset section|بازنشانی بخش|Restore this section's defaults|برگشت این بخش به حالت اولیه
Adjust|تنظیم|Change this limit|تغییر این مقدار
Edit key|ویرایش کلید|Change this API key|تغییر این کلید
Save project|ذخیره پروژه|Save this key and project|ذخیره کلید و پروژه
Paste several|چسباندن چندتایی|Add many keys at once|افزودن چند کلید با هم
Check all|بررسی همه|Test every key|آزمایش همه کلیدها
My exact limits in AI Studio|سقف دقیق پروژه‌ی من در AI Studio|Open your real quotas|دیدن سهمیه واقعی حسابت
Clear|پاک‌کردن|Empty the log|خالی‌کردن لاگ
Technical details|جزئیات فنی|Diagnostics for troubleshooting|اطلاعات عیب‌یابی
Export report|خروجی گزارش|Save a report file|ذخیره فایل گزارش
Flush telemetry|تخلیه صف تله‌متری|Process queued events now|پردازش رویدادهای در صف
Start conversation|شروع مکالمه|Begin talking by voice|شروع گفتگوی صوتی
Stop conversation|توقف مکالمه|End the voice chat|پایان گفتگوی صوتی
Mute microphone|قطع میکروفن|AOne stops hearing you|ای‌وان صدایت را نشنود
Unmute microphone|وصل کردن میکروفن|AOne hears you again|ای‌وان دوباره بشنود
Local|محلی|Voice runs on this computer|صدا روی همین کامپیوتر
Gemini Live||Voice runs through Google|صدا از طریق گوگل
Microphone|میکروفن|Device that records you|دستگاه ضبط صدا
Speaker|بلندگو|Device that plays AOne|دستگاه پخش صدا
Start test|شروع تست|Check the microphone level|بررسی سطح میکروفن
Stop test|توقف تست|End the microphone test|پایان تست
Download and install model|دانلود و نصب مدل|Get the speech model|دریافت مدل صدا
Cancel installation|لغو نصب|Stop the download|توقف دانلود
Speech rate|سرعت گفتار|How fast AOne speaks|تند یا کند حرف زدن
Volume|بلندی صدا|How loud AOne speaks|بلندی صدای ای‌وان
Test text|متن آزمایش|Sentence used for the test|جمله‌ای که خوانده می‌شود
Test voice|آزمایش صدا|Hear a sample|شنیدن نمونه صدا
Speak replies|خواندن پاسخ‌ها|Read answers aloud|پاسخ‌ها با صدا خوانده شوند
Stream speech|خواندن پیوسته|Speak while still writing|هم‌زمان با نوشتن بخواند
Local ASR|ASR محلی|Recognise speech on this computer|تشخیص گفتار روی همین دستگاه
Local TTS|TTS محلی|Make speech on this computer|ساخت صدا روی همین دستگاه
Local real-time recognition|تشخیص زنده محلی|Show words as you speak|هنگام حرف زدن تشخیص دهد
Interrupt AOne when the user speaks|قطع صدای ای‌وان با صحبت کاربر|Your voice stops hers|با حرف زدن تو ساکت شود
Use Local if Live disconnects|بازگشت به Local هنگام قطع Live|Fallback when the connection drops|اگر اتصال قطع شد محلی ادامه دهد
Google connection ID|شناسه اتصال Google|Which Google key to use|کدام کلید گوگل استفاده شود
Live model|مدل Live|Gemini model for live talk|مدل مکالمه زنده
Gemini voice|صدای Gemini|Voice used in live talk|صدای مکالمه زنده
Proactive audio responses|پاسخ صوتی پیش‌دستانه|May speak without being asked|بدون پرسیدن هم حرف بزند
Choose WAV file (maximum 10 MB)|انتخاب فایل WAV (حداکثر ۱۰ مگابایت)|Pick an audio file to transcribe|فایل صوتی برای تبدیل به متن
Transcribe file|تبدیل گفتار به متن|Turn the audio into text|تبدیل صدا به متن
Switch backend|تغییر Backend|Change the voice engine|عوض‌کردن هسته صدا
Copy diagnostics|کپی Diagnostics|Copy the technical status|کپی وضعیت فنی
Use global voice|بازگشت به صدای سراسری|Drop this character's own voice|حذف صدای اختصاصی شخصیت
UI performance capture||Measure how smooth the app runs|سنجش روانی برنامه
Browse folder|انتخاب پوشه|Pick a folder on your computer|انتخاب پوشه از کامپیوتر
`;

const normalize = text => String(text || "").replace(/\s+/g, " ").replace(/[\s:…*.]+$/, "").trim().toLowerCase();

export function buildHelpIndex(source = HELP) {
  const index = new Map();
  for (const line of source.trim().split("\n")) {
    const [en, fa, helpEn, helpFa] = line.split("|");
    for (const name of [en, fa]) if (name) index.set(normalize(name), { en: helpEn, fa: helpFa });
  }
  return index;
}

const CONTROLS = "button,summary,label,input,select,textarea,[role=tab],.kira-setting-row,.kira-glass-switch,.kira-glass-select,.kira-glass-slider";

function namesOf(element) {
  const own = element.matches("input,select,textarea") ? element.closest("label") : element;
  return [
    element.dataset.character,
    element.getAttribute("aria-label"),
    element.getAttribute("title") ?? element.dataset.kiraTitle,
    own?.querySelector(":scope > span, :scope > small, .kira-setting-row__label")?.textContent,
    own?.textContent,
    element.closest(".kira-setting-row")?.querySelector(".kira-setting-row__label")?.textContent
  ];
}

export function findHelp(start, index) {
  for (let element = start?.closest?.(CONTROLS); element; element = element.parentElement?.closest(CONTROLS)) {
    for (const name of namesOf(element)) {
      const help = index.get(normalize(name));
      if (help) return { element, help };
    }
  }
  return null;
}

export function installTooltips(doc = document) {
  const index = buildHelpIndex();
  const tip = doc.createElement("div");
  tip.className = "kira-tooltip";
  tip.setAttribute("role", "tooltip");
  let current = null;
  let timer = 0;

  const hide = () => {
    clearTimeout(timer);
    if (current?.dataset.kiraTitle !== undefined) {
      current.title = current.dataset.kiraTitle;
      delete current.dataset.kiraTitle;
    }
    current = null;
    tip.remove();
  };
  const show = event => {
    const found = findHelp(event.target, index);
    if (found?.element === current) return;
    hide();
    if (!found) return;
    current = found.element;
    // The browser's own title bubble would sit on top of ours.
    if (current.title) {
      current.dataset.kiraTitle = current.title;
      current.removeAttribute("title");
    }
    timer = window.setTimeout(() => {
      const fa = doc.documentElement.dir === "rtl";
      tip.textContent = fa ? found.help.fa : found.help.en;
      tip.dir = fa ? "rtl" : "ltr";
      doc.body.append(tip);
      const box = found.element.getBoundingClientRect();
      const left = box.left + box.width / 2 - tip.offsetWidth / 2;
      const below = box.bottom + 8;
      tip.style.left = `${Math.max(8, Math.min(left, window.innerWidth - tip.offsetWidth - 8))}px`;
      tip.style.top = `${below + tip.offsetHeight > window.innerHeight - 8 ? box.top - tip.offsetHeight - 8 : below}px`;
    }, 350);
  };

  doc.addEventListener("pointerover", show);
  doc.addEventListener("focusin", show);
  doc.addEventListener("focusout", hide);
  doc.addEventListener("pointerdown", () => { clearTimeout(timer); tip.remove(); });
  doc.addEventListener("keydown", event => { if (event.key === "Escape") tip.remove(); });
  doc.addEventListener("scroll", () => tip.remove(), true);
  doc.documentElement.addEventListener("pointerleave", hide);
}
