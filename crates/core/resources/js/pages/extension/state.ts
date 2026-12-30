/**
 * How the states and actions of an extension look in the list: the color says at a glance what runs, what waits for the
 * administrator and what is broken, and an action that turns something on never looks like one that removes it.
 *
 * AI-DLC: unit plugin-manager · story US-PLG-001
 * @aidlc-unit plugin-manager
 * @aidlc-story US-PLG-001
 */

import type { ButtonVariant } from '../../components/Button';
import type { Tone } from '../../components/Card';
import type { IconName } from '../../components/Icon';

/** What the state of an extension is read from. */
export type ExtensionState = {
    tier: string;
    presence: string | null;
    enabled: boolean;
    manageable: boolean;
};

/** A state in words and color. */
export type StateLook = { label: string; tone: Tone };

const PRESENCE: Record<string, StateLook> = {
    pending_approval: { label: 'plugin.manager.presence.pending', tone: 'todo' },
    local_only: { label: 'plugin.manager.presence.local_only', tone: 'new' },
    orphan: { label: 'plugin.manager.presence.orphan', tone: 'bad' },
};

/** Whether the extension runs, or null when turning it on is not (yet) the question. */
export function runningLook(entry: ExtensionState): StateLook | null {
    if (!entry.manageable || (entry.tier !== 'bundled' && entry.tier !== 'service' && entry.presence !== 'installed')) {
        return null;
    }
    return entry.enabled
        ? { label: 'admin.extension.running', tone: 'done' }
        : { label: 'admin.extension.disabled', tone: 'idle' };
}

/** What stands beside it: managed elsewhere, waiting for approval, found on the disk, files missing. */
export function presenceLook(entry: ExtensionState): StateLook | null {
    if (!entry.manageable) {
        return { label: 'plugin.manager.read_only', tone: 'idle' };
    }
    return entry.presence ? (PRESENCE[entry.presence] ?? null) : null;
}

/** Look of an action button. */
export type ActionLook = { variant: ButtonVariant; icon: IconName };

const ACTIONS: Record<string, ActionLook> = {
    enable: { variant: 'success', icon: 'check' },
    approve: { variant: 'success', icon: 'check' },
    adopt: { variant: 'success', icon: 'plus' },
    disable: { variant: 'caution', icon: 'power' },
    rollback: { variant: 'secondary', icon: 'history' },
    reject: { variant: 'danger', icon: 'close' },
    uninstall: { variant: 'danger', icon: 'trash' },
    forget: { variant: 'danger', icon: 'trash' },
    purge: { variant: 'danger', icon: 'trash' },
};

/** Look of `action`; one this list does not know stays neutral. */
export function actionLook(action: string): ActionLook {
    return ACTIONS[action] ?? { variant: 'secondary', icon: 'general' };
}
