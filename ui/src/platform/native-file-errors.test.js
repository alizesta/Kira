import test from "node:test";
import assert from "node:assert/strict";
import { formatNativeFileError } from "./native-file-errors.js";

test("formats native attachment size failures with the file name", () => {
  assert.equal(
    formatNativeFileError({ reason: "size_or_total_limit", name: "large.png" }, "en"),
    "File exceeds the attachment size limit: large.png"
  );
  assert.equal(
    formatNativeFileError({ reason: "size_or_total_limit", name: "large.png" }, "fa"),
    "حجم فایل یا مجموع پیوست‌ها از محدودیت مجاز بیشتر است: large.png"
  );
});

test("formats native attachment read failures with the file name", () => {
  assert.equal(
    formatNativeFileError({ reason: "read_failed", name: "notes.txt" }, "en"),
    "Could not read file: notes.txt"
  );
  assert.equal(
    formatNativeFileError({ reason: "read_failed", name: "notes.txt" }, "fa"),
    "خواندن فایل انجام نشد: notes.txt"
  );
});

test("formats native picker, drop and file-count failures", () => {
  assert.equal(formatNativeFileError({ reason: "drop_read_failed" }, "en"), "Could not read the dropped file.");
  assert.equal(formatNativeFileError({ reason: "dialog_failed" }, "en"), "The native file picker could not be opened.");
  assert.equal(formatNativeFileError({ reason: "file_count_limit" }, "en"), "You can attach up to 5 files.");
  assert.equal(formatNativeFileError({ reason: "file_count_limit" }, "fa"), "حداکثر ۵ فایل را می‌توان پیوست کرد.");
});

test("uses a safe localized fallback for unknown native errors", () => {
  assert.equal(formatNativeFileError({ reason: "unexpected" }, "en"), "Could not receive the file from the operating system.");
  assert.equal(formatNativeFileError({ reason: "unexpected" }, "fa"), "خطا در دریافت فایل از سیستم.");
});

test("does not treat inherited object keys as native error formatters", () => {
  assert.equal(formatNativeFileError({ reason: "__proto__" }, "en"), "Could not receive the file from the operating system.");
  assert.equal(formatNativeFileError({ reason: "constructor" }, "fa"), "خطا در دریافت فایل از سیستم.");
});


test("formats unsupported native file types without constructing placeholder files", () => {
  assert.equal(
    formatNativeFileError({ reason: "unsupported_type", name: "image.bmp" }, "en"),
    "Unsupported file type: image.bmp"
  );
  assert.equal(
    formatNativeFileError({ reason: "unsupported_type", name: "image.bmp" }, "fa"),
    "نوع فایل پشتیبانی نمی‌شود: image.bmp"
  );
});
