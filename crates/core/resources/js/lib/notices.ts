/**
 * The notices of the signed-in administrator on the client: what the bell shows, kept up to date while the page is
 * looked at. The server only says "changed" over a stream; the notices themselves come with an ordinary request, so
 * nothing is lost when the connection is. Without a stream the bell asks once a minute.
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-realtime-notifications
 * @aidlc-adr ADR-admin-shell-realtime-notifications
 */

import { http } from '@inertiajs/react';

/** A notice as the server sends it. */
export type NoticeItem = {
    id: number;
    /** Name of the kind of record. */
    kind: string;
    text: string;
    read: boolean;
    /** ISO 8601, UTC. */
    createdAt: string;
};

/** What the bell shows. `failed`: the last attempt to read it did not work. */
export type Bell = { unread: number; items: NoticeItem[]; loaded: boolean; failed: boolean };

/** Time without a stream after which the bell asks by itself, in milliseconds. */
export const ASK_EVERY = 60_000;
/** Time a stream has to say it is ready before the notices are read without it. */
export const READY_WITHIN = 2_000;
/**
 * Longest time without anybody touching the page after which the bell rests, so that a page left open does not keep the
 * administrator signed in. The server names a shorter one when its sessions end sooner.
 */
export const REST_AFTER = 60 * 60_000;
/** Time between two pages of the admin area in which the stream stays open. */
const BETWEEN_PAGES = 2_000;

/** The part of an `EventSource` the feed uses. */
export type Stream = {
    readyState: number;
    addEventListener: (type: string, listener: () => void) => void;
    close: () => void;
};

/** What the server answers; `restAfter` in seconds. */
export type BellAnswer = { unread: number; items: NoticeItem[]; restAfter?: number };

/** Signed out, or not allowed: asking again is of no use. */
export class NoticesClosed extends Error {}

/** What the feed needs from the browser. */
export type FeedPorts = {
    read: () => Promise<BellAnswer>;
    open: () => Stream;
    visible: () => boolean;
    now: () => number;
};

const CLOSED = 2;
const EMPTY: Bell = { unread: 0, items: [], loaded: false, failed: false };

/** Keeps a {@link Bell} up to date while somebody watches it. */
export class NoticeFeed {
    private state: Bell = EMPTY;
    private readonly watchers = new Set<() => void>();
    private stream: Stream | null = null;
    private ready = false;
    private running = false;
    private over = false;
    private reading = false;
    private again = false;
    private locale: string | null = null;
    private restAfter = REST_AFTER;
    private touched: number;
    private wait: ReturnType<typeof setTimeout> | undefined;
    private ask: ReturnType<typeof setInterval> | undefined;
    private leave: ReturnType<typeof setTimeout> | undefined;

    constructor(private readonly ports: FeedPorts) {
        this.touched = ports.now();
    }

    /** The bell now; the same object until it changes. */
    snapshot = (): Bell => this.state;

    /** Calls `watcher` on every change; returns how to stop. The stream outlives the change from one page to the next. */
    subscribe = (watcher: () => void): (() => void) => {
        if (this.watchers.size === 0) {
            // WHY: whoever was signed out may have signed in again since, so every page tries once.
            this.over = false;
        }
        this.watchers.add(watcher);
        clearTimeout(this.leave);
        this.attend();
        return () => {
            this.watchers.delete(watcher);
            if (this.watchers.size === 0) {
                this.leave = setTimeout(() => this.rest(), BETWEEN_PAGES);
            }
        };
    };

    /** Starts or stops, depending on whether anybody looks at the page. Call it when that may have changed. */
    attend = (): void => {
        const wanted =
            !this.over &&
            this.watchers.size > 0 &&
            this.ports.visible() &&
            this.ports.now() - this.touched < this.restAfter;
        if (wanted && !this.running) {
            this.running = true;
            this.ask = setInterval(this.tick, ASK_EVERY);
            this.connect();
        } else if (!wanted) {
            this.rest();
        }
    };

    /** Somebody uses the page. */
    touch = (): void => {
        this.touched = this.ports.now();
        if (!this.running) {
            this.attend();
        }
    };

    /** The language of the page; the texts are read again in a new one. */
    speak = (locale: string): void => {
        const changed = this.locale !== null && this.locale !== locale;
        this.locale = locale;
        if (changed) {
            void this.refresh();
        }
    };

    /** Reads the notices now; asked again while reading, it reads once more afterwards. */
    refresh = async (): Promise<void> => {
        if (this.reading) {
            this.again = true;
            return;
        }
        this.reading = true;
        try {
            const { unread, items, restAfter } = await this.ports.read();
            this.restAfter = Math.min(REST_AFTER, (restAfter ?? Infinity) * 1000);
            this.show({ unread, items, loaded: true, failed: false });
        } catch (error) {
            if (error instanceof NoticesClosed) {
                this.over = true;
                this.rest();
            } else {
                this.show({ ...this.state, failed: true });
            }
        } finally {
            this.reading = false;
        }
        if (this.again) {
            this.again = false;
            await this.refresh();
        }
    };

    /** Once a minute: rests when nobody is there, and without a stream reads by itself and tries for a new one. */
    private readonly tick = (): void => {
        this.attend();
        if (!this.running || this.ready) {
            return;
        }
        if (this.stream === null) {
            this.connect();
        } else {
            void this.refresh();
        }
    };

    /** Opens a stream; the notices are read once it is ready, or after a moment without it. */
    private connect(): void {
        this.disconnect();
        const stream = this.ports.open();
        this.stream = stream;
        const current = (act: () => void) => () => {
            if (this.stream === stream) {
                act();
            }
        };
        stream.addEventListener(
            'ready',
            current(() => {
                this.ready = true;
                clearTimeout(this.wait);
                void this.refresh();
            }),
        );
        stream.addEventListener(
            'changed',
            current(() => void this.refresh()),
        );
        stream.addEventListener(
            'renew',
            current(() => this.connect()),
        );
        stream.addEventListener(
            'error',
            current(() => {
                this.ready = false;
                // WHY only then: in any other state the browser is already connecting again.
                if (stream.readyState === CLOSED) {
                    this.stream = null;
                }
            }),
        );
        this.wait = setTimeout(() => void this.refresh(), READY_WITHIN);
    }

    private disconnect(): void {
        clearTimeout(this.wait);
        this.stream?.close();
        this.stream = null;
        this.ready = false;
    }

    private rest(): void {
        this.running = false;
        clearInterval(this.ask);
        this.disconnect();
    }

    private show(next: Bell): void {
        this.state = next;
        for (const watcher of this.watchers) {
            watcher();
        }
    }
}

/** What the server answered, when it is what the bell can show. */
function bellOf(data: unknown): BellAnswer {
    let value = data;
    try {
        value = typeof data === 'string' ? JSON.parse(data) : data;
    } catch {
        value = null;
    }
    const bell = value as { unread?: unknown; items?: unknown } | null;
    if (typeof bell?.unread !== 'number' || !Array.isArray(bell.items)) {
        // WHY closed: the sign-in or the change-password page was answered instead.
        throw new NoticesClosed();
    }
    return bell as BellAnswer;
}

/** Sends a request of the bell through Inertia's client, which adds the session token. */
async function send(method: 'get' | 'post', url: string, data?: unknown): Promise<unknown> {
    try {
        const headers = { Accept: 'application/json', 'X-Requested-With': 'XMLHttpRequest' };
        return (await http.getClient().request({ method, url, data, headers })).data;
    } catch (error) {
        const status = (error as { response?: { status: number } }).response?.status;
        throw status === 401 || status === 403 || status === 419 ? new NoticesClosed() : error;
    }
}

/** Marks every notice as read; `base` is the address of the notices screen. */
export async function markAllRead(base: string): Promise<void> {
    await send('post', `${base}/read`, { all: true });
}

let shared: { key: string; feed: NoticeFeed } | null = null;

/** The feed of administrator `admin` whose screen is at `base`; one for the whole visit, whatever pages are opened. */
export function noticeFeed(base: string, admin: string): NoticeFeed {
    const key = `${admin} ${base}`;
    if (shared?.key !== key) {
        const feed = new NoticeFeed({
            read: async () => bellOf(await send('get', `${base}/latest`)),
            open: () => new EventSource(`${base}/stream`),
            visible: () => document.visibilityState === 'visible',
            now: () => Date.now(),
        });
        if (shared === null) {
            document.addEventListener('visibilitychange', () => shared?.feed.attend());
            for (const use of ['pointerdown', 'pointermove', 'keydown', 'wheel']) {
                window.addEventListener(use, () => shared?.feed.touch(), { passive: true });
            }
        }
        shared = { key, feed };
    }
    return shared.feed;
}

/** Reads the notices again after a screen changed them. */
export function refreshNotices(): void {
    void shared?.feed.refresh();
}

/** Filters of the screen. */
export type NoticeFilters = { q: string | null; kind: string | null; state: string | null };

/** Query string of the screen, without what is not set. */
export function noticeQuery(filters: NoticeFilters, page = 1): Record<string, string> {
    const set = Object.entries({ ...filters, page: page > 1 ? String(page) : null });
    return Object.fromEntries(set.filter((entry): entry is [string, string] => Boolean(entry[1])));
}

/** A time of the server in the time zone of the browser. */
export function localTime(iso: string, locale: string): string {
    const time = new Date(iso);
    if (Number.isNaN(time.getTime())) {
        return '';
    }
    try {
        return new Intl.DateTimeFormat(locale, { dateStyle: 'short', timeStyle: 'short' }).format(time);
    } catch {
        // WHY: a site may name a language the browser does not know.
        return new Intl.DateTimeFormat(undefined, { dateStyle: 'short', timeStyle: 'short' }).format(time);
    }
}
