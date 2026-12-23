// Free models need no ticking by the owner: switch each newly discovered one on.
// Paid models are never touched.
export async function enableFreeModels(call) {
  const view = await call("providers.list_models", {});
  let changed = 0;
  for (const { project, models } of view?.projects ?? []) {
    for (const model of models ?? []) {
      if (model.tier !== "free" || model.present === false || model.enabled) continue;
      await call("providers.set_model_pref", { project, model: model.id, enabled: true });
      changed += 1;
    }
  }
  return changed;
}

export function keepFreeModelsEnabled(call, everyMs = 60000) {
  let running = false;
  const run = async () => {
    if (running) return;
    running = true;
    // The core may not be ready yet, or discovery may not have run; the next pass retries.
    try { await enableFreeModels(call); } catch { /* retried on the next pass */ }
    running = false;
  };
  void run();
  return setInterval(run, everyMs);
}
