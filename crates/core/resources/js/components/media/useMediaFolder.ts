/**
 * State of the media browser: the folder shown, and the changes made to it.
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-media-manager
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-media-manager
 */

import { useEffect, useState } from 'react';
import { useT } from '../../lib/i18n';
import {
    changeMedia,
    listMedia,
    MediaError,
    uploadMedia,
    type MediaAction,
    type MediaListing,
    type MediaPlace,
} from '../../lib/media';

/** Pause after typing before the folder is searched, in milliseconds. */
const SEARCH_PAUSE = 300;

/** The folder of `category` and `store` the browser shows, and what can be done in it. */
export function useMediaFolder(base: string, category: string, store: string) {
    const t = useT();
    const [folder, setFolder] = useState('');
    const [search, setSearch] = useState('');
    const [page, setPage] = useState(1);
    const [shown, setShown] = useState<MediaListing | null>(null);
    const [version, setVersion] = useState(0);
    const [loading, setLoading] = useState(true);
    /** Why the folder could not be read, apart from why a change was refused: reading it again clears only the first. */
    const [listError, setListError] = useState<string | null>(null);
    const [errors, setErrors] = useState<string[]>([]);
    const [progress, setProgress] = useState<{ done: number; total: number } | null>(null);
    const place: MediaPlace = { category, folder, ...(store ? { store } : {}) };

    const explain = (error: unknown): string => {
        if (error instanceof MediaError && error.detail) {
            return error.detail;
        }
        const messages: Record<number, string> = {
            403: 'admin.media.error.forbidden',
            404: 'admin.media.error.missing',
            413: 'admin.media.error.too_large',
        };
        return t((error instanceof MediaError && messages[error.status]) || 'admin.media.error.failed');
    };

    useEffect(() => {
        const abort = new AbortController();
        const timer = window.setTimeout(
            () => {
                setLoading(true);
                listMedia(base, { category, folder, ...(store ? { store } : {}) }, search, page, abort.signal)
                    .then((found) => {
                        setShown(found);
                        setListError(null);
                        setLoading(false);
                    })
                    .catch((error: unknown) => {
                        if (!abort.signal.aborted) {
                            setShown(null);
                            setListError(explain(error));
                            setLoading(false);
                        }
                    });
            },
            search ? SEARCH_PAUSE : 0,
        );
        return () => {
            window.clearTimeout(timer);
            abort.abort();
        };
        // WHY not `explain`: it is new on every render, which is no reason to read the folder again.
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [base, category, store, folder, search, page, version]);

    const reload = () => setVersion((value) => value + 1);

    const open = (next: string) => {
        setErrors([]);
        setSearch('');
        setPage(1);
        setFolder(next);
    };

    /** Runs one change; `true` when it was done. */
    const change = async (action: MediaAction, fields: { name: string; new_name?: string }): Promise<boolean> => {
        setErrors([]);
        try {
            await changeMedia(base, action, place, fields);
            return true;
        } catch (error) {
            setErrors([explain(error)]);
            return false;
        } finally {
            reload();
        }
    };

    /** Uploads the files one after the other and reports each that is refused; the address of the last one stored. */
    const upload = async (files: File[]): Promise<string | null> => {
        const refused: string[] = [];
        let last: string | null = null;
        setErrors([]);
        for (const [index, file] of files.entries()) {
            setProgress({ done: index, total: files.length });
            const limit = shown?.maxMb;
            if (limit !== undefined && file.size > limit * 1024 * 1024) {
                refused.push(`${file.name}: ${t('admin.media.error.too_large')}`);
                continue;
            }
            try {
                last = (await uploadMedia(base, place, file)).file.url;
            } catch (error) {
                refused.push(`${file.name}: ${explain(error)}`);
            }
        }
        setProgress(null);
        setErrors(refused);
        setPage(1);
        reload();
        return last;
    };

    return {
        folder,
        open,
        search,
        setSearch: (value: string) => {
            setPage(1);
            setSearch(value);
        },
        setPage,
        shown,
        loading,
        /** Whether what is shown is the folder asked for, and not the one left a moment ago. */
        settled: shown?.folder === folder,
        errors: listError ? [listError, ...errors] : errors,
        progress,
        change,
        upload,
    };
}
