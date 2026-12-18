import test from "node:test";
import assert from "node:assert/strict";
import { formatRequestFailure } from "./request-error.js";

test("bad_request displays the provider HTTP status and safe API reason", () => {
  assert.equal(
    formatRequestFailure({
      code: "bad_request",
      detail: "provider refused the request (HTTP 400, INVALID_ARGUMENT)",
      fallback: "The response failed (error code: bad_request).",
      known: { bad_request: "The provider rejected the request. Check its model and request parameters." },
    }),
    "The provider rejected the request. Check its model and request parameters. [HTTP 400, INVALID_ARGUMENT]",
  );
});

test("known errors retain their friendly message and append safe HTTP diagnostics", () => {
  assert.equal(
    formatRequestFailure({
      code: "quota",
      detail: "provider quota reached (HTTP 429, RESOURCE_EXHAUSTED)",
      fallback: "request failed",
      known: { quota: "Provider quota reached." },
    }),
    "Provider quota reached. [HTTP 429, RESOURCE_EXHAUSTED]",
  );
});

test("arbitrary provider text and credential-like values are not copied into diagnostics", () => {
  assert.equal(
    formatRequestFailure({
      code: "bad_request",
      detail: "HTTP 400, api_key=do-not-display, SECRET_VALUE",
      fallback: "The request failed.",
      known: { bad_request: "The provider rejected the request." },
    }),
    "The provider rejected the request. [HTTP 400]",
  );
});

test("non-HTTP details are omitted", () => {
  assert.equal(
    formatRequestFailure({
      code: "bad_request",
      detail: "request body rejected: api_key=do-not-display",
      fallback: "The request failed.",
      known: { bad_request: "The provider rejected the request." },
    }),
    "The provider rejected the request.",
  );
});
