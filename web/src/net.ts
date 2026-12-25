import type { ClientMsg, ErrorKind, Hello, Reason, ServerMsg, State, Steal } from "./protocol";

export interface Session {
  code: string;
  name: string;
  token: string;
}

/** Storage can be blocked or full. The game works without it; only rejoining is lost. */
const store = (kind: "local" | "session") => ({
  get<T>(key: string): T | null {
    try {
      return JSON.parse((kind === "local" ? localStorage : sessionStorage).getItem(`wp:${key}`) ?? "null");
    } catch {
      return null;
    }
  },
  set(key: string, value: unknown) {
    try {
      const s = kind === "local" ? localStorage : sessionStorage;
      if (value === null) s.removeItem(`wp:${key}`);
      else s.setItem(`wp:${key}`, JSON.stringify(value));
    } catch {
      /* see above */
    }
  },
});
export const local = store("local");
/** Per tab, so two tabs on one laptop can be two players. */
export const tab = store("session");

export interface Handlers {
  welcome(you: number, session: Session): void;
  state(state: State): void;
  reject(word: string, reason: Reason, queued: boolean): void;
  steals(word: number, steals: Steal[]): void;
  error(error: ErrorKind): void;
  online(online: boolean): void;
}

/** One seat at one table. Reconnects by itself until it is closed. */
export class Connection {
  private ws: WebSocket | null = null;
  private closed = false;
  private tries = 0;
  private timer = 0;
  private session: Session | null = null;

  constructor(
    private hello: Hello,
    private on: Handlers,
  ) {
    this.open();
    document.addEventListener("visibilitychange", this.wake);
    window.addEventListener("online", this.wake);
  }

  send(msg: ClientMsg) {
    if (this.ws?.readyState === WebSocket.OPEN) this.ws.send(JSON.stringify(msg));
  }

  close() {
    this.closed = true;
    clearTimeout(this.timer);
    document.removeEventListener("visibilitychange", this.wake);
    window.removeEventListener("online", this.wake);
    this.ws?.close();
  }

  /** Phones drop the connection while asleep. Don't wait for the retry timer once they wake. */
  private wake = () => {
    if (document.visibilityState === "visible" && !this.closed && !this.ws) {
      clearTimeout(this.timer);
      this.open();
    }
  };

  private open() {
    const ws = new WebSocket(`${location.protocol === "https:" ? "wss" : "ws"}://${location.host}/ws`);
    this.ws = ws;
    ws.onopen = () => {
      const s = this.session;
      ws.send(JSON.stringify(s ? { t: "join", code: s.code, name: s.name, token: s.token } : this.hello));
    };
    ws.onmessage = (e) => this.receive(JSON.parse(e.data));
    ws.onclose = () => {
      if (this.ws !== ws) return;
      this.ws = null;
      if (this.closed) return;
      this.on.online(false);
      this.timer = window.setTimeout(() => this.open(), Math.min(400 * 1.6 ** this.tries++, 5000));
    };
  }

  private receive(msg: ServerMsg) {
    switch (msg.t) {
      case "welcome":
        this.tries = 0;
        this.session = { code: msg.code, name: this.hello.name, token: msg.token };
        this.on.welcome(msg.you, this.session);
        this.on.online(true);
        break;
      case "state":
        this.on.state(msg);
        break;
      case "reject":
        this.on.reject(msg.word, msg.reason, msg.queued);
        break;
      case "steals":
        this.on.steals(msg.word, msg.steals);
        break;
      case "error":
        if (msg.error === "bad_message") break;
        this.close();
        this.on.error(msg.error);
    }
  }
}
