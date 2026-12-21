const invoke = window.__TAURI__?.core.invoke;
const appWindow = window.__TAURI__?.window.getCurrentWindow();

const heading = document.getElementById("state-heading");
const subtitle = document.getElementById("state-subtitle");
const windowsVersion = document.getElementById("win-value");
const patchStatus = document.getElementById("patch-value");
const action = document.getElementById("action-btn");
const feedback = document.getElementById("feedback");

let currentState;

function showNotice(notice) {
  feedback.textContent = notice?.message ?? "";
  feedback.className = notice?.message ? `feedback feedback--${notice.kind}` : "feedback";
}

function showError(error, fallback) {
  const message = typeof error === "string" ? error : error?.message;
  showNotice({ kind: "error", message: message || fallback });
}

function renderAction(state, busy = state.busy) {
  action.className = `action-btn action-btn--${state.primary_action}`;
  action.disabled = busy || !state.action_enabled;
  action.textContent = busy ? state.busy_label : state.action_label;
  action.setAttribute("aria-busy", String(busy));
}

function render(state) {
  currentState = state;
  heading.textContent = state.heading;
  subtitle.textContent = state.subtitle;
  windowsVersion.textContent = state.windows_label;
  windowsVersion.dataset.status = state.windows_compatible ? "ok" : "error";
  patchStatus.textContent = state.installed_label;
  patchStatus.dataset.status = state.installed ? "installed" : "neutral";
  renderAction(state);
  showNotice(state.notice);
}

async function runPrimaryAction() {
  if (action.disabled || !currentState?.action_enabled) return;

  renderAction(currentState, true);
  showNotice(null);
  try {
    render(await invoke(`${currentState.primary_action}_patch`));
  } catch (error) {
    const state = await invoke("get_app_state").catch(() => currentState);
    render(state);
    showError(error, "Operation failed.");
  }
}

action.addEventListener("click", runPrimaryAction);
document.getElementById("btn-close").addEventListener("click", () => appWindow?.close());
document.getElementById("btn-minimize").addEventListener("click", () => appWindow?.minimize());

document.getElementById("author-link").addEventListener("click", async (event) => {
  event.preventDefault();
  try {
    await invoke("open_author_profile");
  } catch (error) {
    showError(error, "Could not open the default browser.");
  }
});

async function initialize() {
  try {
    if (!invoke) throw new Error("Backend bridge unavailable.");
    const state = await invoke("get_app_state");
    render(state);
    if (state.auto_uninstall && state.primary_action === "uninstall") {
      await runPrimaryAction();
    }
  } catch (error) {
    heading.textContent = "System status unavailable";
    action.textContent = "Unavailable";
    action.disabled = true;
    showError(error, "Could not read system status.");
  }
}

initialize();
