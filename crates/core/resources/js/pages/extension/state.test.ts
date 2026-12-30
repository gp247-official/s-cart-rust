import { describe, expect, it } from 'vite-plus/test';

import { actionLook, presenceLook, runningLook, type ExtensionState } from './state';

const built = (enabled: boolean): ExtensionState => ({ tier: 'bundled', presence: null, enabled, manageable: true });
const package_ = (presence: string, enabled = false): ExtensionState => ({
    tier: 'declarative',
    presence,
    enabled,
    manageable: true,
});

describe('the state of an extension', () => {
    it('says whether it runs, in different colors', () => {
        expect(runningLook(built(true))?.tone).toBe('done');
        expect(runningLook(built(false))?.tone).toBe('idle');
        expect(runningLook(package_('installed', true))?.tone).toBe('done');
    });

    it('says what waits for the administrator or is broken, and nothing about running', () => {
        expect(presenceLook(package_('pending_approval'))?.tone).toBe('todo');
        expect(presenceLook(package_('orphan'))?.tone).toBe('bad');
        expect(presenceLook(package_('local_only'))?.tone).toBe('new');
        expect(runningLook(package_('pending_approval'))).toBeNull();
    });

    it('is one word for a plain installed one, and for one managed with the application', () => {
        expect(presenceLook(package_('installed', true))).toBeNull();
        const managed = { ...built(true), manageable: false };
        expect(runningLook(managed)).toBeNull();
        expect(presenceLook(managed)?.label).toBe('plugin.manager.read_only');
    });
});

describe('the actions of an extension', () => {
    it('look apart: turn on, turn off, remove', () => {
        const looks = ['enable', 'disable', 'uninstall', 'rollback'].map((action) => actionLook(action).variant);
        expect(looks).toEqual(['success', 'caution', 'danger', 'secondary']);
        expect(actionLook('something-new').variant).toBe('secondary');
    });
});
