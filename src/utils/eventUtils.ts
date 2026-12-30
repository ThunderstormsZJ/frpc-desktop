import { listen } from "@tauri-apps/api/event";

export const isTauriEnv = () =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

const baseUrl = () => import.meta.env.BASE_URL || "/";

export const publicUrl = (path: string) =>
  `${baseUrl()}${path.replace(/^\/+/, "")}`;

export type EventCallback<T> = (event: { payload: T }) => void;

type WebListener = (payload: unknown) => void;

let eventSource: EventSource | null = null;
const webListeners = new Map<string, Set<WebListener>>();

function ensureEventSource() {
  if (eventSource || typeof window === "undefined") {
    return;
  }
  eventSource = new EventSource(`${baseUrl()}api/events`);
  eventSource.onmessage = event => {
    try {
      const message = JSON.parse(event.data) as {
        channel?: string;
        payload?: unknown;
      };
      if (!message.channel) {
        return;
      }
      const listeners = webListeners.get(message.channel);
      if (!listeners) {
        return;
      }
      listeners.forEach(listener => listener(message.payload));
    } catch {
      // Ignore malformed keep-alive frames.
    }
  };
}

export function listenEvent<T>(
  channel: string,
  handler: EventCallback<T>
): Promise<() => void> {
  if (isTauriEnv()) {
    return listen<T>(channel, handler);
  }
  ensureEventSource();
  const listener: WebListener = payload => handler({ payload: payload as T });
  let listeners = webListeners.get(channel);
  if (!listeners) {
    listeners = new Set();
    webListeners.set(channel, listeners);
  }
  listeners.add(listener);
  return Promise.resolve(() => {
    listeners?.delete(listener);
    if (listeners && listeners.size === 0) {
      webListeners.delete(channel);
    }
  });
}

const success = <T>(data: T): ApiResponse<T> => ({
  bizCode: "A1000",
  data,
  message: "successful."
});

function handleLocalRoute(path: string, args?: any): Promise<ApiResponse<any>> | null {
  switch (path) {
    case "system/openUrl": {
      const url = args?.url;
      if (typeof url === "string" && url) {
        window.open(url, "_blank", "noopener,noreferrer");
      }
      return Promise.resolve(success(null));
    }
    case "system/relaunchApp": {
      window.location.reload();
      return Promise.resolve(success(null));
    }
    case "log/openFrpcLogFile":
    case "log/openAppLogFile":
    case "system/openAppData":
      return Promise.resolve(success(null));
    case "system/selectLocalFile":
      return Promise.resolve(success({ canceled: true, path: "" }));
    default:
      return null;
  }
}

export async function webRequest<T>(
  path: string,
  params?: any
): Promise<ApiResponse<T>> {
  const local = handleLocalRoute(path, params);
  if (local) {
    return local;
  }
  const response = await fetch(`${baseUrl()}api/ipc`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ path, args: params ?? null })
  });
  if (!response.ok) {
    throw new Error(`HTTP ${response.status}`);
  }
  return (await response.json()) as ApiResponse<T>;
}
