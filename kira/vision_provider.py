"""Qt-independent execution adapter for Vision-capable AI providers."""
from __future__ import annotations

from .vision_pipeline import needs_heavy_vision


class VisionProviderExecutor:
    """Execute one routed Vision request without owning capture, UI or frame lifecycle."""

    def __init__(self, router):
        if router is None:
            raise ValueError("a Vision router is required")
        self.router = router

    def execute(self, image, *, context="", ocr_text="", cancel_event=None):
        def cancelled():
            return bool(cancel_event is not None and cancel_event.is_set())

        if cancelled():
            raise RuntimeError("Vision request cancelled")
        question = str(context or "").strip()[:1200]
        extracted_text = str(ocr_text or "").strip()
        heavy_ocr = needs_heavy_vision(question, extracted_text)
        route_id = self.router.vision_route_id(heavy=heavy_ocr)
        if cancelled():
            raise RuntimeError("Vision request cancelled")
        if not route_id:
            raise RuntimeError(
                "هیچ مدل Vision فعالی پیدا نشد. یک Route بینایی انتخاب کن یا برای Provider سفارشی vision_enabled را فعال کن."
            )
        prompt = (
            "این تصویر یک فریم از صفحهٔ مانیتور کاربر است؛ ممکن است دسکتاپ، یک برنامه یا بازی باشد. "
            "نوع محیط را فقط از شواهد قابل مشاهده تشخیص بده و هیچ‌وقت همهٔ فریم‌ها را بازی فرض نکن. "
            "فقط واقعیت‌های قابل مشاهده را گزارش کن و حدس نزن. اگر متن OCR در اختیار داری، آن را سرنخ کمکی "
            "بدان، نه حقیقت قطعی. اگر زمینه یا سؤال کاربر داده شده، دقیقاً به همان پاسخ بده؛ در غیر این صورت "
            "وضعیت فعلی را کوتاه و کاربردی توضیح بده.\\n"
            + "اگر تغییر یا رخداد معناداری دیده می‌شود—مثل بازشدن برنامه یا پنجرهٔ جدید، پیام یا دیالوگ مهم، "
              "خطای واضح، تکمیل یک مرحله، پیشرفت قابل مشاهده، یا اتفاق مهم داخل بازی—در انتها یک خط جدا بنویس: "
              "[HIGHLIGHT:نوع] و پس از آن یک جملهٔ کوتاه، صمیمی و طبیعی به فارسی؛ نوع برای دسکتاپ یکی از "
              "progress، success، error، dialog یا app و برای بازی یکی از death، win، danger، funny یا rare باشد. "
              "مثل همراهی که کنار کاربر نشسته و فقط وقتی نکته‌ای واقعاً ارزش گفتن دارد واکنش نشان می‌دهد. "
              "حرکت نشانگر، اسکرول عادی، تایپ معمولی یا فریم تکراری را رخداد مهم حساب نکن. اگر چیزی ارزش گفتن "
              "نداشت، خط HIGHLIGHT را اصلاً ننویس.\\n"
            + (("زمینه/سؤال کاربر: " + question + "\\n") if question else "")
            + (("متن استخراج‌شدهٔ محلی از تصویر: " + str(ocr_text or "")[:1800]) if ocr_text else "")
        )
        with self.router.vision_scope(route_id, heavy=heavy_ocr):
            response = self.router.chat_stream(
                [{
                    "role": "user",
                    "content": question or "فریم فعلی بازی را بررسی کن.",
                    "images": [image],
                }],
                prompt,
                0.2,
                cancel_event=cancel_event,
            )
        if cancelled():
            raise RuntimeError("Vision request cancelled")
        if isinstance(response, dict):
            if response.get("interrupted") or response.get("stopped"):
                raise RuntimeError("تحلیل Vision پیش از تکمیل متوقف شد.")
            response = response.get("text", "")
        return str(response or "").strip()
