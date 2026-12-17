import { useCallback, useEffect, useState } from "react";
import { GlassButton, GlassPanel } from "@kira/glass";
import type { SettingsDomainClient } from "./domain-client";
import {
  connectionTestMessage,
  connectionTestSucceeded,
  credentialAvailabilityMessage,
  needsCredentialReentry,
  providerValidationMessage
} from "./connection-test.js";

type Dict = Record<string, unknown>;

interface TestableProvider {
  providerId: string;
  label: string;
}

const asRecord = (value: unknown): Dict =>
  value !== null && typeof value === "object" && !Array.isArray(value) ? value as Dict : {};

const text = (value: unknown, fallback = ""): string => typeof value === "string" ? value : fallback;

function errorMessage(error: unknown, fa: boolean): string {
  return error instanceof Error ? error.message : fa ? "درخواست ناموفق بود." : "Request failed.";
}

/** Lets the owner check a saved provider key on demand. The Core reads the key and returns a status only. */
export function ProviderConnectionTestPanel({ client, fa }: { client: SettingsDomainClient; fa: boolean }) {
  const [providers, setProviders] = useState<TestableProvider[]>([]);
  const [results, setResults] = useState<Record<string, {
    ok: boolean;
    credential: string;
    validation: string;
    needsReentry: boolean;
    message: string;
  }>>({});
  const [testing, setTesting] = useState("");
  const [loadError, setLoadError] = useState("");

  const load = useCallback(async () => {
    const snapshot = asRecord(await client.call("providers.get_routes"));
    const rows = Array.isArray(snapshot.providers) ? snapshot.providers as unknown[] : [];
    const routes = Array.isArray(snapshot.routes) ? snapshot.routes as unknown[] : [];
    const hasGoogleRoute = routes.some(item => {
      const route = asRecord(item);
      return text(route.provider_id, text(route.provider)) === "google";
    });
    const customProviders = rows.flatMap(item => {
      const row = asRecord(item);
      const providerId = text(row.provider_id);
      if (!providerId || providerId === "google") return [];
      return [{ providerId, label: text(row.label, providerId) }];
    });
    setProviders([
      ...(hasGoogleRoute ? [{ providerId: "google", label: "Google / Gemini" }] : []),
      ...customProviders
    ]);
  }, [client]);

  useEffect(() => {
    let active = true;
    void load().catch(error => { if (active) setLoadError(errorMessage(error, fa)); });
    return () => { active = false; };
  }, [load, fa]);

  const test = async (provider: TestableProvider) => {
    setTesting(provider.providerId);
    try {
      const reply = asRecord(await client.call("providers.test_connection", { provider_id: provider.providerId }));
      const availability = text(reply.availability, "unknown");
      const validation = text(reply.validation, "unknown");
      const httpStatus = Number.isInteger(reply.http_status) ? reply.http_status as number : undefined;
      const hasStructuredState = typeof reply.availability === "string" && typeof reply.validation === "string";
      setResults(current => ({
        ...current,
        [provider.providerId]: {
          ok: connectionTestSucceeded(reply),
          credential: credentialAvailabilityMessage(availability, provider.label, fa),
          validation: providerValidationMessage(validation, provider.label, httpStatus, fa),
          needsReentry: needsCredentialReentry(availability),
          message: hasStructuredState ? "" : connectionTestMessage(reply, provider.label, fa)
        }
      }));
    } catch (error) {
      setResults(current => ({
        ...current,
        [provider.providerId]: {
          ok: false,
          credential: credentialAvailabilityMessage("unknown", provider.label, fa),
          validation: errorMessage(error, fa),
          needsReentry: false,
          message: ""
        }
      }));
    } finally {
      setTesting("");
    }
  };

  if (providers.length === 0 && !loadError) return null;
  return <GlassPanel className="kira-domain-panel">
    <div className="kira-domain-heading">
      <div>
        <h3>{fa ? "تست اتصال Providerها" : "Provider connection test"}</h3>
        <p>{fa
          ? "کلید ذخیره‌شده توسط هسته خوانده و با Provider بررسی می‌شود؛ خود کلید هرگز به رابط کاربری نمی‌رسد."
          : "The Core reads the saved key and checks it with the provider; the key itself never reaches the interface."}</p>
      </div>
    </div>
    {loadError && <p className="kira-domain-status" role="alert">{loadError}</p>}
    <div className="kira-connection-test-list">
      {providers.map(provider => {
        const result = results[provider.providerId];
        return <div className="kira-connection-test-row" key={provider.providerId}>
          <div className="kira-connection-test-row__head">
            <div className="kira-connection-test-row__meta">
              <strong dir="auto">{provider.label}</strong>
              <span className="kira-connection-test-row__id" dir="ltr">{provider.providerId}</span>
            </div>
            <GlassButton disabled={testing !== ""} onClick={() => void test(provider)}>
              {testing === provider.providerId ? (fa ? "در حال تست..." : "Testing...") : (fa ? "تست اتصال" : "Test connection")}
            </GlassButton>
          </div>
          {result && <div className="kira-connection-test-row__status" role="status" data-ok={result.ok}>
            <p dir="auto"><strong>{fa ? "وضعیت مخزن امن:" : "Local credential store:"}</strong> {result.credential}</p>
            <p dir="auto"><strong>{fa ? "اعتبارسنجی Provider:" : "Provider validation:"}</strong> {result.validation}</p>
            {result.needsReentry && <p className="kira-domain-status" role="alert" dir="auto">
              {provider.providerId === "google"
                ? (fa ? "کلید را در فیلد Google / Gemini همین بخش دوباره وارد و ذخیره کن." : "Re-enter and securely save the key in the Google / Gemini field in this section.")
                : (fa ? "نیاز به ورود دوباره کلید API؛ از فرم Provider استفاده کن." : "API key needs re-entry; use the Provider editor below.")}
            </p>}
            {result.message && <p dir="auto">{result.message}</p>}
          </div>}
        </div>;
      })}
    </div>
  </GlassPanel>;
}
