import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';

import {
    ASK_EVERY,
    NoticeFeed,
    NoticesClosed,
    READY_WITHIN,
    REST_AFTER,
    localTime,
    noticeQuery,
    type BellAnswer,
    type NoticeItem,
    type Stream,
} from './notices';

/** A stream the test speaks through. */
class FakeStream implements Stream {
    readyState = 1;
    private readonly listeners = new Map<string, () => void>();
    addEventListener = (type: string, listener: () => void) => void this.listeners.set(type, listener);
    close = () => {
        this.readyState = 2;
    };
    say(type: string) {
        this.listeners.get(type)?.();
    }
    /** The browser gives up on it. */
    die() {
        this.readyState = 2;
        this.say('error');
    }
}

const item: NoticeItem = { id: 1, kind: 'Order', text: 'New order', read: false, createdAt: '2026-01-02T03:04:05Z' };

/** A feed on fake ports. */
function setUp() {
    const streams: FakeStream[] = [];
    const page = { visible: true };
    const read = vi.fn(async (): Promise<BellAnswer> => ({ unread: 1, items: [item] }));
    const feed = new NoticeFeed({
        read,
        open: () => {
            const stream = new FakeStream();
            streams.push(stream);
            return stream;
        },
        visible: () => page.visible,
        now: () => Date.now(),
    });
    const open = () => streams.filter((stream) => stream.readyState !== 2);
    return { feed, streams, open, page, read };
}

const settle = () => vi.advanceTimersByTimeAsync(0);

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

describe('NoticeFeed', () => {
    it('reads the notices once the stream is ready, and again on every news', async () => {
        const { feed, streams, read } = setUp();
        const changed = vi.fn();
        feed.subscribe(changed);
        expect(read).not.toHaveBeenCalled();
        streams[0].say('ready');
        await settle();
        expect(feed.snapshot()).toEqual({ unread: 1, items: [item], loaded: true, failed: false });
        expect(changed).toHaveBeenCalledTimes(1);
        streams[0].say('changed');
        await settle();
        expect(read).toHaveBeenCalledTimes(2);
        await vi.advanceTimersByTimeAsync(5 * ASK_EVERY);
        expect(read).toHaveBeenCalledTimes(2);
    });

    it('reads once more, not twice, when news come while it reads', async () => {
        const { feed, streams, read } = setUp();
        feed.subscribe(() => {});
        for (const said of ['ready', 'changed', 'changed']) {
            streams[0].say(said);
        }
        await settle();
        expect(read).toHaveBeenCalledTimes(2);
    });

    it('asks once a minute without a stream and keeps trying for one', async () => {
        const { feed, streams, read } = setUp();
        feed.subscribe(() => {});
        streams[0].die();
        await vi.advanceTimersByTimeAsync(READY_WITHIN);
        expect(read).toHaveBeenCalledTimes(1);
        await vi.advanceTimersByTimeAsync(ASK_EVERY);
        expect(streams).toHaveLength(2);
        expect(read).toHaveBeenCalledTimes(2);
        streams[1].say('ready');
        await vi.advanceTimersByTimeAsync(3 * ASK_EVERY);
        expect(streams).toHaveLength(2);
        expect(read).toHaveBeenCalledTimes(3);
    });

    it('asks once a minute when something on the way holds the stream back', async () => {
        const { feed, streams, read } = setUp();
        feed.subscribe(() => {});
        await vi.advanceTimersByTimeAsync(2 * ASK_EVERY);
        expect(read).toHaveBeenCalledTimes(3);
        expect(streams).toHaveLength(1);
    });

    it('opens another stream at once when the server ends one', async () => {
        const { feed, streams, open } = setUp();
        feed.subscribe(() => {});
        streams[0].say('ready');
        streams[0].say('renew');
        expect(streams).toHaveLength(2);
        expect(open()).toEqual([streams[1]]);
        streams[0].say('error');
        await settle();
        expect(open()).toEqual([streams[1]]);
    });

    it('holds a stream only while the page is looked at', async () => {
        const { feed, streams, open, page } = setUp();
        const stop = feed.subscribe(() => {});
        page.visible = false;
        feed.attend();
        expect(open()).toHaveLength(0);
        page.visible = true;
        feed.attend();
        expect(open()).toHaveLength(1);
        stop();
        const next = feed.subscribe(() => {});
        await vi.advanceTimersByTimeAsync(ASK_EVERY);
        expect(streams).toHaveLength(2);
        next();
        await vi.advanceTimersByTimeAsync(ASK_EVERY);
        expect(open()).toHaveLength(0);
    });

    it('rests on a page nobody touches and wakes when somebody does', async () => {
        const { feed, open } = setUp();
        feed.subscribe(() => {});
        await vi.advanceTimersByTimeAsync(REST_AFTER + ASK_EVERY);
        expect(open()).toHaveLength(0);
        feed.touch();
        expect(open()).toHaveLength(1);
    });

    it('rests sooner where sessions end sooner', async () => {
        const { feed, streams, open, read } = setUp();
        read.mockResolvedValue({ unread: 0, items: [], restAfter: 120 });
        feed.subscribe(() => {});
        streams[0].say('ready');
        await vi.advanceTimersByTimeAsync(ASK_EVERY);
        expect(open()).toHaveLength(1);
        await vi.advanceTimersByTimeAsync(ASK_EVERY);
        expect(open()).toHaveLength(0);
    });

    it('stops once signed out, and keeps what it shows through any other failure', async () => {
        const { feed, streams, open, read } = setUp();
        feed.subscribe(() => {});
        streams[0].say('ready');
        await settle();
        read.mockRejectedValueOnce(new Error('offline'));
        streams[0].say('changed');
        await settle();
        expect(feed.snapshot()).toMatchObject({ unread: 1, loaded: true, failed: true });
        read.mockRejectedValueOnce(new NoticesClosed());
        streams[0].say('changed');
        await settle();
        expect(open()).toHaveLength(0);
        feed.touch();
        expect(open()).toHaveLength(0);
    });

    it('tries again on the next page, where somebody may have signed in', async () => {
        const { feed, open, read } = setUp();
        read.mockRejectedValueOnce(new NoticesClosed());
        const stop = feed.subscribe(() => {});
        await feed.refresh();
        expect(open()).toHaveLength(0);
        stop();
        feed.subscribe(() => {});
        expect(open()).toHaveLength(1);
    });

    it('reads the notices again in another language', async () => {
        const { feed, read } = setUp();
        for (const locale of ['en', 'en', 'vi']) {
            feed.speak(locale);
        }
        await settle();
        expect(read).toHaveBeenCalledTimes(1);
    });
});

describe('noticeQuery', () => {
    it('leaves out what is not set', () => {
        expect(noticeQuery({ q: '', kind: null, state: 'unread' })).toEqual({ state: 'unread' });
        expect(noticeQuery({ q: 'mug', kind: 'Order', state: null }, 2)).toEqual({
            q: 'mug',
            kind: 'Order',
            page: '2',
        });
    });
});

describe('localTime', () => {
    it('shows nothing for a time it cannot read and copes with an unknown language', () => {
        expect(localTime('', 'en')).toBe('');
        expect(localTime(item.createdAt, 'en')).toContain('26');
        expect(localTime(item.createdAt, 'not a language')).not.toBe('');
    });
});
