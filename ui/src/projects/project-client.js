/**
 * Projects feature client: typed command mapping over the shared Core bridge.
 * Native folder selection remains a platform adapter and is intentionally not here.
 */
export function createProjectClient(callCore) {
  if (typeof callCore !== "function") {
    throw new TypeError("Project client requires the Core bridge transport");
  }

  return Object.freeze({
    list() {
      return callCore("project.list", {}, "kira");
    },

    add(path, name) {
      const folder = String(path || "").trim();
      const label = String(name || "").trim();
      if (!folder) throw new TypeError("Project path is required");
      return callCore("project.add", label ? { path: folder, name: label } : { path: folder }, "kira");
    },

    select(projectId) {
      const id = String(projectId || "").trim();
      if (!id) throw new TypeError("Project id is required");
      return callCore("project.select", { project_id: id }, "kira");
    },

    remove(projectId) {
      const id = String(projectId || "").trim();
      if (!id) throw new TypeError("Project id is required");
      return callCore("project.remove", { project_id: id }, "kira");
    }
  });
}
