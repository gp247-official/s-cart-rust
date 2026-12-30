/**
 * Requests and small rules of the media library (ADR-admin-shell-media-manager), shared by its screen and by the picker
 * of every form. The browser names a category, a store and folders below them; the server settles the rest.
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-media-manager
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-media-manager
 * @aidlc-story US-UI-004
 * @aidlc-adr ADR-admin-shell-media-manager
 */

import { http } from '@inertiajs/react';

/** A file of the library. */
export type MediaFile = {
    name: string;
    /** Address a record stores; `null` until the file gets a usable name. */
    url: string | null;
    thumb: string | null;
    image: boolean;
    size: number;
    /** Seconds since 1970. */
    modified: number;
};

/** One page of a folder. */
export type MediaListing = {
    folder: string;
    /** `accept` attribute of the file dialog. */
    accept: string;
    maxMb: number;
    listing: {
        folders: string[];
        files: MediaFile[];
        total: number;
        page: number;
        pages: number;
        truncated: boolean;
    };
};

/** Where the browser is. */
export type MediaPlace = { category: string; store?: string; folder: string };

/** A refused request: the message to show, or `null` when only the status is known. */
export class MediaError extends Error {
    constructor(
        readonly status: number,
        readonly detail: string | null,
    ) {
        super(detail ?? `The media library answered ${status}`);
    }
}

/** First validation message of an error answer. */
export function firstMessage(body: unknown): string | null {
    const errors = (body as { errors?: Record<string, unknown> } | null)?.errors;
    if (!errors) {
        return null;
    }
    for (const value of Object.values(errors)) {
        const message: unknown = Array.isArray(value) ? value[0] : value;
        if (typeof message === 'string') {
            return message;
        }
    }
    return null;
}

/** The part of an HTTP error that says what the server answered. */
type Refused = { response?: { status: number; data: unknown } };

/** Parses `text`; `null` when it is no JSON. */
function parsed(text: unknown): unknown {
    try {
        return typeof text === 'string' ? JSON.parse(text) : text;
    } catch {
        return null;
    }
}

/**
 * Sends a request of the media library through Inertia's client, which adds the session token, and returns the JSON
 * answer; throws a {@link MediaError} when refused.
 */
async function request<T>(method: 'get' | 'post', url: string, data?: unknown, signal?: AbortSignal): Promise<T> {
    try {
        const response = await http
            .getClient()
            .request({ method, url, data, signal, headers: { Accept: 'application/json' } });
        return parsed(response.data) as T;
    } catch (error) {
        const answer = (error as Refused).response;
        if (!answer) {
            throw error;
        }
        throw new MediaError(answer.status, answer.status === 422 ? firstMessage(parsed(answer.data)) : null);
    }
}

/** Query string of a listing. */
export function listQuery(place: MediaPlace, search: string, page: number): string {
    const query = new URLSearchParams({ category: place.category });
    if (place.store) {
        query.set('store', place.store);
    }
    if (place.folder) {
        query.set('folder', place.folder);
    }
    if (search.trim()) {
        query.set('q', search.trim());
    }
    if (page > 1) {
        query.set('page', String(page));
    }
    return query.toString();
}

/** A page of a folder. */
export function listMedia(base: string, place: MediaPlace, search: string, page: number, signal?: AbortSignal) {
    return request<MediaListing>('get', `${base}/list?${listQuery(place, search, page)}`, undefined, signal);
}

/** Uploads one file. */
export function uploadMedia(base: string, place: MediaPlace, file: File) {
    const form = new FormData();
    form.set('category', place.category);
    if (place.store) {
        form.set('store', place.store);
    }
    form.set('folder', place.folder);
    form.set('file', file);
    return request<{ file: MediaFile }>('post', `${base}/file`, form);
}

/** What can be done to a file or a folder. */
export type MediaAction = 'file/rename' | 'file/delete' | 'folder' | 'folder/delete';

/** Changes a file or a folder. */
export function changeMedia(
    base: string,
    action: MediaAction,
    place: MediaPlace,
    fields: { name: string; new_name?: string },
) {
    return request<{ file?: MediaFile }>('post', `${base}/${action}`, { ...place, ...fields });
}

/** Folders from the top of the category down to `folder`, each with the path that opens it. */
export function crumbs(folder: string): { name: string; folder: string }[] {
    const segments = folder.split('/').filter((segment) => segment !== '');
    return segments.map((name, index) => ({ name, folder: segments.slice(0, index + 1).join('/') }));
}

/** `folder` with `name` below it. */
export function below(folder: string, name: string): string {
    return folder ? `${folder}/${name}` : name;
}

/** A size for people: `820 B`, `12 KB`, `3.4 MB`. */
export function fileSize(bytes: number): string {
    if (bytes < 1024) {
        return `${bytes} B`;
    }
    const kilobytes = bytes / 1024;
    return kilobytes < 1024 ? `${Math.round(kilobytes)} KB` : `${(kilobytes / 1024).toFixed(1)} MB`;
}

/** Store whose folder is `imageFolder` (`/data/banner/STO-…`); empty for the shared part or before one is known. */
export function storeOfFolder(imageFolder: string | null): string {
    return imageFolder?.split('/')[3] ?? '';
}

/** Whether `value` is a location a preview may load: a path of the site or an http(s) address. */
export function previewable(value: string): boolean {
    const trimmed = value.trim();
    if (trimmed === '' || trimmed.startsWith('//') || trimmed.includes('\\')) {
        return false;
    }
    return /^https?:\/\//i.test(trimmed) || !/^[a-z][a-z0-9+.-]*:/i.test(trimmed);
}

/** Extension of a file name in capitals, shown for a file without a picture. */
export function extensionLabel(name: string): string {
    const dot = name.lastIndexOf('.');
    return dot > 0 ? name.slice(dot + 1).toUpperCase() : '?';
}

/** Whether `value` is a file of the media library, not an address typed for another place. */
export function inLibrary(value: string): boolean {
    return value.trim().startsWith('/data/');
}
