/**
 * Folders and files of one folder of the media library.
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-media-manager
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-media-manager
 */

import { useT } from '../../lib/i18n';
import { extensionLabel, fileSize, type MediaFile } from '../../lib/media';

const TILE = 'overflow-hidden rounded-lg border border-gray-200 bg-white dark:border-gray-700 dark:bg-gray-800';
const ACTION =
    'rounded px-1 text-xs text-gray-600 underline hover:text-gray-900 dark:text-gray-300 dark:hover:text-white';

type MediaGridProps = {
    folders: string[];
    files: MediaFile[];
    canWrite: boolean;
    onOpen: (folder: string) => void;
    /** Choosing a file for a form; without it the files are only looked at. */
    onPick?: (file: MediaFile) => void;
    onRename: (file: MediaFile) => void;
    onDelete: (file: MediaFile) => void;
    onDeleteFolder: (folder: string) => void;
    testId: string;
};

/** The grid; a file opens in a new tab, or is chosen when a form asks for one. */
export function MediaGrid({
    folders,
    files,
    canWrite,
    onOpen,
    onPick,
    onRename,
    onDelete,
    onDeleteFolder,
    testId,
}: MediaGridProps) {
    const t = useT();
    return (
        <ul className="grid grid-cols-2 gap-3 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-6" data-testid={testId}>
            {folders.map((folder) => (
                <li key={`folder-${folder}`} className={TILE} data-testid={`${testId}-folder`}>
                    <button
                        type="button"
                        onClick={() => onOpen(folder)}
                        className="flex h-28 w-full items-center justify-center text-4xl focus-visible:outline-2 focus-visible:outline-brand-600"
                        aria-label={t('admin.media.open_folder', { name: folder })}
                        data-testid={`${testId}-folder-open`}
                    >
                        <span aria-hidden="true">📁</span>
                    </button>
                    <div className="space-y-1 p-2">
                        <p className="truncate text-xs font-medium" title={folder}>
                            {folder}
                        </p>
                        {canWrite ? (
                            <button
                                type="button"
                                className={ACTION}
                                onClick={() => onDeleteFolder(folder)}
                                aria-label={`${t('action.delete')} ${folder}`}
                                data-testid={`${testId}-folder-delete`}
                            >
                                {t('action.delete')}
                            </button>
                        ) : null}
                    </div>
                </li>
            ))}
            {files.map((file) => (
                <li key={file.name} className={TILE} data-testid={`${testId}-file`}>
                    <Preview file={file} onPick={onPick} testId={testId} />
                    <div className="space-y-1 p-2">
                        <p className="truncate text-xs font-medium" title={file.name}>
                            {file.name}
                        </p>
                        <p className="text-xs text-gray-500 dark:text-gray-400">{fileSize(file.size)}</p>
                        {file.url === null ? (
                            <p className="text-xs text-amber-700 dark:text-amber-400">
                                {t('admin.media.rename_first')}
                            </p>
                        ) : null}
                        {canWrite ? (
                            <div className="flex flex-wrap gap-1">
                                <button
                                    type="button"
                                    className={ACTION}
                                    onClick={() => onRename(file)}
                                    aria-label={`${t('admin.media.rename')} ${file.name}`}
                                    data-testid={`${testId}-file-rename`}
                                >
                                    {t('admin.media.rename')}
                                </button>
                                <button
                                    type="button"
                                    className={ACTION}
                                    onClick={() => onDelete(file)}
                                    aria-label={`${t('action.delete')} ${file.name}`}
                                    data-testid={`${testId}-file-delete`}
                                >
                                    {t('action.delete')}
                                </button>
                            </div>
                        ) : null}
                    </div>
                </li>
            ))}
        </ul>
    );
}

/** Picture or type of a file, which chooses it or opens it. */
function Preview({ file, onPick, testId }: { file: MediaFile; onPick?: (file: MediaFile) => void; testId: string }) {
    const t = useT();
    const frame =
        'flex h-28 w-full items-center justify-center bg-gray-50 focus-visible:outline-2 focus-visible:outline-brand-600 dark:bg-gray-900';
    const face =
        file.image && file.url !== null ? (
            <img src={file.thumb ?? file.url} alt="" loading="lazy" className="h-full w-full object-contain" />
        ) : (
            <span className="text-sm font-semibold text-gray-500 dark:text-gray-400">{extensionLabel(file.name)}</span>
        );
    if (file.url === null) {
        return <div className={frame}>{face}</div>;
    }
    return onPick ? (
        <button
            type="button"
            className={frame}
            onClick={() => onPick(file)}
            aria-label={t('admin.media.choose_file', { name: file.name })}
            data-testid={`${testId}-file-pick`}
        >
            {face}
        </button>
    ) : (
        <a
            href={file.url}
            target="_blank"
            rel="noreferrer"
            className={frame}
            aria-label={t('admin.media.open_file', { name: file.name })}
            data-testid={`${testId}-file-open`}
        >
            {face}
        </a>
    );
}
