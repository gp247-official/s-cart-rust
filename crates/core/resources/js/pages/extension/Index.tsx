/**
 * Extension screen (`core::extension/Index`): every extension of the four tiers with what its tier cannot do,
 * the package upload and the lifecycle actions. Administrators only.
 *
 * AI-DLC: unit plugin-manager · story US-PLG-001
 * @aidlc-unit plugin-manager
 * @aidlc-story US-PLG-001
 * @aidlc-story US-PLG-config-code-filter
 * @aidlc-story US-plugin-manager-extension-tiers
 * @aidlc-story US-PLG-005
 * @aidlc-adr ADR-plugin-manager-marketplace-online-install
 */

import { Link, router, useForm, usePage } from '@inertiajs/react';
import { useRef, useState, type FormEvent } from 'react';
import { Button, buttonClass } from '../../components/Button';
import { Badge, Card, EmptyState } from '../../components/Card';
import { Icon } from '../../components/Icon';
import { ConfirmDialog } from '../../components/ConfirmDialog';
import { Checkbox, TextField } from '../../components/form';
import { OwnPasswordField } from '../../components/OwnPasswordField';
import AdminLayout from '../../layouts/AdminLayout';
import { actionLook, presenceLook, runningLook } from './state';
import { useT } from '../../lib/i18n';
import { adminUrl, type AdminSharedProps } from '../../lib/types';

type Presence = 'absent' | 'local_only' | 'pending_approval' | 'installed' | 'orphan';

type Entry = {
    group: string;
    tier: string;
    tier_label: string;
    limits: string;
    key: string;
    name: string;
    code: string;
    config_group: string;
    active_version: string | null;
    pending_version: string | null;
    on_disk: string[];
    presence: Presence | null;
    enabled: boolean;
    store_scoped: boolean;
    permissions: string[];
    auth: string | null;
    link: string | null;
    manageable: boolean;
    licensed: boolean;
    service: ServiceState | null;
};

/** State of an external service (P2). */
type ServiceState = {
    base_url: string;
    allow_private_network: boolean;
    circuit: 'closed' | 'open';
    last_error: string | null;
    reported_version: string | null;
    capabilities: string[];
    pending_capabilities: string[];
    pending_permissions: string[];
    pending_hash: string | null;
};

/** A newer marketplace release of an installed extension. */
type UpdateNotice = {
    group: string;
    key: string;
    current: string;
    available: string;
    support: 'rust' | 'unconfirmed';
    bundled: boolean;
    link: string | null;
    /** A license must be entered or renewed first. */
    license_needed: boolean;
    /** Lowest version that can be updated directly, when the running one is below it. */
    blocked_below: string | null;
};

/** A stored per-plugin license. */
type LicenseView = {
    key: string;
    masked: string;
    status: { valid: boolean; reason: string; expire: string | null; checked: boolean };
};

/** A configuration group of the plugin list with how many listed plugins it holds. */
type Group = { key: string; label: string; count: number };

type IndexProps = {
    entries: Entry[];
    type: string | null;
    groups: Group[];
    uploadMb: number;
    updates: { notices: UpdateNotice[]; error: string | null; checked_at: number | null };
    licenses: LicenseView[];
    /** Whether the marketplace can be asked, and whether packages can be installed from it. */
    marketplace: { enabled: boolean; installs: boolean };
};

/** Actions that cannot be undone ask first. */
const DESTRUCTIVE = new Set(['uninstall', 'forget', 'purge', 'reject']);

/** URL slug of a group. */
function slugOf(group: string): string {
    return group === 'Templates' ? 'template' : 'plugin';
}

/** Actions offered for an entry in its state. */
function actionsOf(entry: Entry): string[] {
    if (!entry.manageable) {
        return [];
    }
    if (entry.tier === 'bundled') {
        // WHY: bundled plugins are code in the binary; they are turned on and off, never removed.
        return [entry.enabled ? 'disable' : 'enable'];
    }
    if (entry.tier === 'service') {
        const running = entry.active_version !== null;
        const pending = entry.pending_version !== null ? ['approve', 'reject'] : [];
        return running ? [entry.enabled ? 'disable' : 'enable', ...pending, 'uninstall'] : pending;
    }
    switch (entry.presence) {
        case 'installed':
            return [entry.enabled ? 'disable' : 'enable', 'rollback', 'uninstall'];
        case 'pending_approval':
            return ['reject'];
        case 'orphan':
            return ['forget'];
        case 'local_only':
            return ['adopt', 'purge'];
        default:
            return [];
    }
}

/** Translation key of an action button. */
function actionLabel(action: string): string {
    switch (action) {
        case 'enable':
            return 'admin.extension.enable';
        case 'disable':
            return 'admin.extension.disable';
        case 'uninstall':
            return 'admin.extension.remove';
        default:
            return `plugin.manager.${action}`;
    }
}

/** Extension screen. */
export default function Index({ entries, type, groups, uploadMb, updates, licenses, marketplace }: IndexProps) {
    const t = useT();
    const { app, errors } = usePage<AdminSharedProps & { errors: Record<string, string> }>().props;
    const url = (path: string) => adminUrl(path, app.adminPrefix);
    const [pending, setPending] = useState<{ entry: Entry; action: string } | null>(null);
    const [busy, setBusy] = useState(false);
    const [chosen, setChosen] = useState<string[]>([]);
    // WHY: filtering by group is instant and client-side, as in S-Cart PHP; no chosen group shows every row.
    const visible = chosen.length === 0 ? entries : entries.filter((entry) => chosen.includes(entry.config_group));
    const toggle = (group: string) =>
        setChosen((current) => (current.includes(group) ? current.filter((g) => g !== group) : [...current, group]));

    // WHY the license too: an update of a paid extension may be refused for it.
    const refused = errors.action ?? errors.online ?? errors.license;

    const run = (entry: Entry, action: string) => {
        const data: Record<string, string> = {};
        if (action === 'adopt') {
            data.version = entry.on_disk[entry.on_disk.length - 1] ?? '';
        }
        if (action === 'approve') {
            data.hash = entry.service?.pending_hash ?? '';
        }
        setBusy(true);
        router.post(url(`/extension/${slugOf(entry.group)}/${encodeURIComponent(entry.key)}/${action}`), data, {
            preserveScroll: true,
            onFinish: () => {
                setBusy(false);
                setPending(null);
            },
        });
    };
    const ask = (entry: Entry, action: string) =>
        DESTRUCTIVE.has(action) ? setPending({ entry, action }) : run(entry, action);
    const filter = (nextType: string | null) => {
        setChosen([]);
        router.get(url('/extension'), nextType ? { type: nextType } : {}, { preserveState: true });
    };

    return (
        <AdminLayout titleKey="plugin.manager.title">
            <UploadCard uploadMb={uploadMb} url={url('/extension/upload')} />
            <ServiceCard url={url('/extension/services')} />
            {marketplace.enabled ? <UpdatesCard updates={updates} installs={marketplace.installs} url={url} /> : null}
            {refused ? (
                <p
                    className="rounded bg-red-50 dark:bg-red-950 p-3 text-sm text-red-700 dark:text-red-300"
                    data-testid="plugin-manager-index-error"
                    role="alert"
                >
                    {refused}
                </p>
            ) : null}
            <Card
                testId="plugin-manager-index-list"
                actions={
                    <div className="flex flex-wrap items-center gap-2">
                        {marketplace.enabled ? (
                            <Link
                                className="inline-flex min-h-6 items-center text-sm text-brand-600 dark:text-brand-300 underline"
                                href={url(`/extension/online?type=${type ?? 'plugin'}`)}
                                data-testid="plugin-manager-index-online"
                            >
                                {t('admin.extension.online')}
                            </Link>
                        ) : null}
                        {[null, 'plugin', 'template'].map((slug) => (
                            <Button
                                key={slug ?? 'all'}
                                variant={type === slug ? 'primary' : 'secondary'}
                                testId={`plugin-manager-index-filter-${slug ?? 'all'}`}
                                onClick={() => filter(slug)}
                            >
                                {slug === null
                                    ? t('admin.extension.filter_all')
                                    : t(slug === 'plugin' ? 'plugin.manager.plugins' : 'plugin.manager.templates')}
                            </Button>
                        ))}
                    </div>
                }
            >
                {groups.length > 0 ? (
                    <GroupFilter
                        groups={groups}
                        total={entries.length}
                        chosen={chosen}
                        onToggle={toggle}
                        onClear={() => setChosen([])}
                    />
                ) : null}
                {entries.length === 0 ? (
                    <EmptyState message={t('admin.extension.empty')} testId="plugin-manager-index-empty" />
                ) : (
                    <div className="-mx-4 overflow-x-auto">
                        <table className="stack-table">
                            <thead>
                                <tr>
                                    <th>{t('admin.extension.name')}</th>
                                    <th>{t('plugin.manager.tier')}</th>
                                    <th>{t('plugin.manager.active_version')}</th>
                                    <th>{t('admin.extension.status')}</th>
                                    <th>{t('admin.extension.action')}</th>
                                </tr>
                            </thead>
                            <tbody>
                                {visible.length === 0 ? (
                                    <tr data-testid="plugin-config-filter-empty">
                                        <td colSpan={5} className="text-center text-gray-500 dark:text-gray-400">
                                            {t('admin.extension.filter_empty')}
                                        </td>
                                    </tr>
                                ) : null}
                                {visible.map((entry) => {
                                    const running = runningLook(entry);
                                    const presence = presenceLook(entry);
                                    return (
                                        <tr
                                            key={`${entry.group}/${entry.tier}/${entry.key}`}
                                            data-testid="plugin-manager-index-row"
                                            data-key={entry.key}
                                            data-group={entry.group}
                                            data-config-group={entry.config_group}
                                        >
                                            <td>
                                                <div className="font-semibold">{entry.name}</div>
                                                <div className="font-mono text-xs text-gray-500 dark:text-gray-400">
                                                    {entry.key}
                                                </div>
                                                {entry.service ? <ServiceDetails entry={entry} url={url} /> : null}
                                                {entry.licensed ? (
                                                    <LicenseForm
                                                        entry={entry}
                                                        license={licenses.find(
                                                            (l) => l.key === `${entry.group}.${entry.key}`,
                                                        )}
                                                        url={url(
                                                            `/extension/license/${slugOf(entry.group)}/${encodeURIComponent(entry.key)}`,
                                                        )}
                                                    />
                                                ) : null}
                                            </td>
                                            <td data-label={t('plugin.manager.tier')} data-tier={entry.tier_label}>
                                                <div className="text-gray-600 dark:text-gray-300">
                                                    {t(entry.limits)}
                                                </div>
                                            </td>
                                            <td
                                                className="font-mono text-xs"
                                                data-label={t('plugin.manager.active_version')}
                                            >
                                                {entry.active_version ?? '-'}
                                                {entry.pending_version ? (
                                                    <div className="text-amber-600 dark:text-amber-400">
                                                        {t('plugin.manager.pending_version')}: {entry.pending_version}
                                                    </div>
                                                ) : null}
                                            </td>
                                            <td
                                                data-testid="plugin-manager-index-presence"
                                                title={
                                                    entry.presence === 'orphan'
                                                        ? t('plugin.error.orphan_source_missing')
                                                        : undefined
                                                }
                                                data-label={t('admin.extension.status')}
                                            >
                                                <div className="flex flex-wrap gap-1 max-md:justify-end">
                                                    {running ? (
                                                        <Badge
                                                            tone={running.tone}
                                                            testId="plugin-manager-index-enabled"
                                                        >
                                                            {t(running.label)}
                                                        </Badge>
                                                    ) : null}
                                                    {presence ? (
                                                        <Badge tone={presence.tone}>{t(presence.label)}</Badge>
                                                    ) : null}
                                                </div>
                                            </td>
                                            <td data-label={t('admin.extension.action')}>
                                                <div className="flex flex-wrap gap-1.5 max-md:justify-end">
                                                    {entry.pending_version !== null && entry.service === null ? (
                                                        <a
                                                            className={buttonClass('primary', 'sm')}
                                                            href={url(
                                                                `/extension/${slugOf(entry.group)}/${encodeURIComponent(entry.key)}/review`,
                                                            )}
                                                            data-testid="plugin-manager-index-review"
                                                        >
                                                            {t('plugin.manager.review')}
                                                        </a>
                                                    ) : null}
                                                    {actionsOf(entry).map((action) => (
                                                        <Button
                                                            size="sm"
                                                            key={action}
                                                            variant={actionLook(action).variant}
                                                            busy={busy}
                                                            testId={`plugin-manager-index-${action}`}
                                                            onClick={() => ask(entry, action)}
                                                        >
                                                            <Icon name={actionLook(action).icon} className="size-4" />
                                                            {t(actionLabel(action))}
                                                        </Button>
                                                    ))}
                                                </div>
                                            </td>
                                        </tr>
                                    );
                                })}
                            </tbody>
                        </table>
                    </div>
                )}
            </Card>
            <ConfirmDialog
                open={pending !== null}
                message={
                    pending?.action === 'disable' && collectsMoney(pending.entry)
                        ? `${t('plugin.service.disable_payment_note')} ${t('plugin.manager.confirm')}`
                        : t('plugin.manager.confirm')
                }
                confirmLabel={t('action.confirm_yes')}
                cancelLabel={t('action.confirm_cancel')}
                busy={busy}
                testId="plugin-manager-index-confirm"
                onConfirm={() => pending && run(pending.entry, pending.action)}
                onCancel={() => setPending(null)}
            />
        </AdminLayout>
    );
}

/** Configuration group chips of the plugin list: "All (N)" first, a group with no plugin shown but disabled. */
function GroupFilter({
    groups,
    total,
    chosen,
    onToggle,
    onClear,
}: {
    groups: Group[];
    total: number;
    chosen: string[];
    onToggle: (group: string) => void;
    onClear: () => void;
}) {
    const t = useT();
    const chip = (active: boolean) =>
        `rounded-full border px-3 py-1 text-xs ${active ? 'border-brand-600 bg-brand-600 text-white' : 'border-field dark:border-gray-500'} disabled:opacity-40`;
    return (
        <div className="mb-3 flex flex-wrap items-center gap-2" data-testid="plugin-config-filter">
            <span className="text-sm text-gray-500 dark:text-gray-400">{t('admin.extension.filter_by_group')}</span>
            <button
                type="button"
                className={chip(chosen.length === 0)}
                aria-pressed={chosen.length === 0}
                data-testid="plugin-config-filter-clear"
                onClick={onClear}
            >
                {t('admin.extension.filter_all')} ({total})
            </button>
            {groups.map((group) => (
                <button
                    key={group.key}
                    type="button"
                    className={chip(chosen.includes(group.key))}
                    aria-pressed={chosen.includes(group.key)}
                    aria-disabled={group.count === 0}
                    disabled={group.count === 0}
                    data-testid={`plugin-config-filter-chip-${group.key}`}
                    onClick={() => onToggle(group.key)}
                >
                    {t(group.label)} (<span data-testid={`plugin-config-filter-count-${group.key}`}>{group.count}</span>
                    )
                </button>
            ))}
        </div>
    );
}

/** The package upload. */
function UploadCard({ uploadMb, url }: { uploadMb: number; url: string }) {
    const t = useT();
    const form = useForm<{ package: File | null }>({ package: null });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(url, { forceFormData: true, preserveScroll: true, onSuccess: () => form.reset() });
    };
    return (
        <Card
            title={t('plugin.manager.upload')}
            hint={t('plugin.manager.upload_hint', { mb: uploadMb })}
            testId="plugin-manager-index-upload"
        >
            <form onSubmit={submit} className="flex flex-wrap items-center gap-3" noValidate>
                <input
                    type="file"
                    accept=".zip"
                    name="package"
                    aria-label={t('plugin.manager.upload')}
                    className="max-w-full"
                    data-testid="plugin-manager-index-upload-file"
                    onChange={(event) => form.setData('package', event.target.files?.[0] ?? null)}
                />
                <div>
                    <Button type="submit" busy={form.processing} testId="plugin-manager-index-upload-submit">
                        {t('admin.extension.import_submit')}
                    </Button>
                </div>
                {form.errors.package ? (
                    <p
                        className="w-full text-sm text-red-600 dark:text-red-400"
                        role="alert"
                        data-testid="plugin-manager-index-upload-error"
                    >
                        {form.errors.package}
                    </p>
                ) : null}
            </form>
        </Card>
    );
}

/** Whether an external service takes payments: turned off, it may still report money it was already asked to collect. */
function collectsMoney(entry: Pick<Entry, 'service'>): boolean {
    return entry.service?.capabilities.some((capability) => capability.split('@')[0] === 'payment') ?? false;
}

/** Health, capabilities and the pending manifest of an external service (P2). */
function ServiceDetails({ entry, url }: { entry: Entry; url: (path: string) => string }) {
    const t = useT();
    const [open, setOpen] = useState<'secret' | 'address' | null>(null);
    /** A form is waiting for the service: closed now, it could not say that the change was refused. */
    const [trying, setTrying] = useState(false);
    const changeSecret = useRef<HTMLButtonElement>(null);
    const changeAddress = useRef<HTMLButtonElement>(null);
    const service = entry.service;
    if (!service) {
        return null;
    }
    const address = (action: string) => url(`/extension/services/${encodeURIComponent(entry.key)}/${action}`);
    const act = (action: string) => router.post(address(action), {}, { preserveScroll: true });
    const toggle = (form: 'secret' | 'address') => setOpen(open === form ? null : form);
    const close = () => {
        // The button that was pressed goes away with the form.
        (open === 'secret' ? changeSecret : changeAddress).current?.focus();
        setOpen(null);
    };
    const formId = `service-form-${entry.key}`;
    return (
        <div className="mt-1 space-y-1 text-xs" data-testid="plugin-manager-service-details">
            <div className="font-mono text-gray-500 dark:text-gray-400">{service.base_url}</div>
            <span
                className={
                    service.circuit === 'open'
                        ? 'rounded bg-red-100 dark:bg-red-900 px-2 py-0.5 text-red-700 dark:text-red-300'
                        : 'rounded bg-green-100 dark:bg-green-900 px-2 py-0.5 text-green-700 dark:text-green-400'
                }
                data-testid="plugin-manager-service-circuit"
            >
                {t(service.circuit === 'open' ? 'plugin.service.hidden' : 'plugin.service.offered')}
            </span>
            {service.last_error ? (
                <span className="ml-2 text-red-600 dark:text-red-400" data-testid="plugin-manager-service-error">
                    {t(`plugin.error.${service.last_error}`)}
                </span>
            ) : null}
            {service.capabilities.length > 0 ? (
                <div data-testid="plugin-manager-service-capabilities">{service.capabilities.join(', ')}</div>
            ) : null}
            {entry.pending_version !== null ? (
                <div className="text-amber-600 dark:text-amber-400" data-testid="plugin-manager-service-pending">
                    {t('plugin.service.pending_capabilities')}: {service.pending_capabilities.join(', ') || '-'}
                    <div data-testid="plugin-manager-service-pending-permissions">
                        {t('plugin.service.pending_permissions')}: {service.pending_permissions.join(', ') || '-'}
                    </div>
                </div>
            ) : null}
            {service.reported_version && service.reported_version !== entry.active_version ? (
                <div
                    className="text-amber-600 dark:text-amber-400"
                    data-testid="plugin-manager-service-manifest-changed"
                >
                    {t('plugin.service.manifest_changed')}
                </div>
            ) : null}
            <div className="flex flex-wrap gap-1">
                <Button
                    size="sm"
                    variant="secondary"
                    testId="plugin-manager-service-check"
                    onClick={() => act('check')}
                >
                    {t('plugin.service.check')}
                </Button>
                <Button
                    size="sm"
                    variant="secondary"
                    testId="plugin-manager-service-refresh"
                    onClick={() => act('refresh')}
                >
                    {t('plugin.service.refresh')}
                </Button>
                <Button
                    size="sm"
                    variant="secondary"
                    ref={changeSecret}
                    disabled={trying}
                    aria-expanded={open === 'secret'}
                    aria-controls={open === 'secret' ? formId : undefined}
                    aria-label={`${t('plugin.service.change_secret')}: ${entry.name}`}
                    testId="plugin-manager-service-change-secret"
                    onClick={() => toggle('secret')}
                >
                    {t('plugin.service.change_secret')}
                </Button>
                <Button
                    size="sm"
                    variant="secondary"
                    ref={changeAddress}
                    disabled={trying}
                    aria-expanded={open === 'address'}
                    aria-controls={open === 'address' ? formId : undefined}
                    aria-label={`${t('plugin.service.change_address')}: ${entry.name}`}
                    testId="plugin-manager-service-change-address"
                    onClick={() => toggle('address')}
                >
                    {t('plugin.service.change_address')}
                </Button>
            </div>
            {open === 'secret' ? (
                <ServiceSecretForm id={formId} url={address('secret')} onTrying={setTrying} onDone={close} />
            ) : null}
            {open === 'address' ? (
                <ServiceAddressForm
                    // Another address came from the server: start from that one.
                    key={service.base_url}
                    id={formId}
                    service={service}
                    url={address('endpoint')}
                    onTrying={setTrying}
                    onDone={close}
                />
            ) : null}
        </div>
    );
}

type ServiceChangeProps = {
    /** Id of the form, which begins the ids of its fields. */
    id: string;
    url: string;
    /** Told when the server starts and stops trying the change on the service. */
    onTrying: (trying: boolean) => void;
    onDone: () => void;
};

/** A new shared key of a service; the server tries it on the service before it saves it. */
function ServiceSecretForm({ id, url, onTrying, onDone }: ServiceChangeProps) {
    const t = useT();
    const form = useForm({ secret: '', current_password: '' });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(url, {
            preserveScroll: true,
            onStart: () => onTrying(true),
            onFinish: () => onTrying(false),
            onSuccess: onDone,
            onError: () => form.setData('current_password', ''),
        });
    };
    return (
        <form
            id={id}
            onSubmit={submit}
            className="max-w-md space-y-3 py-2"
            data-testid="plugin-manager-service-secret-form"
            noValidate
        >
            <p className="text-gray-600 dark:text-gray-300">{t('plugin.service.change_secret_hint')}</p>
            <TextField
                label={t('plugin.service.new_secret')}
                name={`${id}-new-secret`}
                type="password"
                autoComplete="off"
                value={form.data.secret}
                error={form.errors.secret}
                testId="plugin-manager-service-new-secret"
                onChange={(value) => form.setData('secret', value)}
            />
            <OwnPasswordField
                id={id}
                value={form.data.current_password}
                hint={t('admin.own_password.service_hint')}
                error={form.errors.current_password}
                testId="plugin-manager-service-secret-password"
                onChange={(value) => form.setData('current_password', value)}
            />
            <div className="flex justify-end">
                <Button type="submit" busy={form.processing} testId="plugin-manager-service-secret-save">
                    {t('action.save')}
                </Button>
            </div>
        </form>
    );
}

/** A new address of a service; the server asks for the service there before it saves it. */
function ServiceAddressForm({ id, service, url, onTrying, onDone }: ServiceChangeProps & { service: ServiceState }) {
    const t = useT();
    const form = useForm({
        base_url: service.base_url,
        allow_private_network: service.allow_private_network,
        current_password: '',
    });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(url, {
            preserveScroll: true,
            onStart: () => onTrying(true),
            onFinish: () => onTrying(false),
            onSuccess: onDone,
            onError: () => form.setData('current_password', ''),
        });
    };
    return (
        <form
            id={id}
            onSubmit={submit}
            className="max-w-md space-y-3 py-2"
            data-testid="plugin-manager-service-address-form"
            noValidate
        >
            <p className="text-gray-600 dark:text-gray-300">{t('plugin.service.change_address_hint')}</p>
            <TextField
                label={t('plugin.service.new_address')}
                name={`${id}-new-address`}
                value={form.data.base_url}
                error={form.errors.base_url}
                testId="plugin-manager-service-new-address"
                onChange={(value) => form.setData('base_url', value)}
            />
            <Checkbox
                label={t('plugin.service.allow_private_network')}
                name={`${id}-private`}
                checked={form.data.allow_private_network}
                testId="plugin-manager-service-address-private"
                onChange={(checked) => form.setData('allow_private_network', checked)}
            />
            <OwnPasswordField
                id={id}
                value={form.data.current_password}
                hint={t('admin.own_password.service_hint')}
                error={form.errors.current_password}
                testId="plugin-manager-service-address-password"
                onChange={(value) => form.setData('current_password', value)}
            />
            <div className="flex justify-end">
                <Button type="submit" busy={form.processing} testId="plugin-manager-service-address-save">
                    {t('action.save')}
                </Button>
            </div>
        </form>
    );
}

/** The per-plugin license of a paid extension: last characters, status, and a field to save a new one. */
function LicenseForm({ entry, license, url }: { entry: Entry; license?: LicenseView; url: string }) {
    const t = useT();
    const form = useForm<{ license: string }>({ license: '' });
    const status = license?.status;
    const state = !status || !status.checked ? 'unchecked' : status.valid ? 'valid' : 'warning';
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(url, { preserveScroll: true, onSuccess: () => form.reset() });
    };
    return (
        <form
            onSubmit={submit}
            className="mt-1 flex items-end gap-2 text-xs"
            data-testid="plugin-manager-license"
            noValidate
        >
            <div className="w-48">
                <TextField
                    label={t('plugin.license.label')}
                    name={`license-${entry.key}`}
                    value={form.data.license}
                    error={form.errors.license}
                    autoComplete="off"
                    testId="plugin-manager-license-input"
                    onChange={(value) => form.setData('license', value)}
                />
            </div>
            <span data-testid="plugin-manager-license-state" data-state={state}>
                {license ? `${license.masked} · ` : ''}
                {t(`plugin.license.${state === 'warning' ? `reason.${status?.reason ?? 'invalid'}` : state}`)}
            </span>
            <div>
                <Button type="submit" busy={form.processing} testId="plugin-manager-license-save">
                    {t('plugin.license.save')}
                </Button>
            </div>
        </form>
    );
}

/** Registration of an external service: URL, shared key, private network. */
function ServiceCard({ url }: { url: string }) {
    const t = useT();
    const form = useForm<{
        base_url: string;
        secret: string;
        allow_private_network: boolean;
        current_password: string;
    }>({
        base_url: '',
        secret: '',
        allow_private_network: false,
        current_password: '',
    });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(url, {
            preserveScroll: true,
            onSuccess: () => form.reset(),
            onError: () => form.setData('current_password', ''),
        });
    };
    return (
        <Card
            title={t('plugin.service.register')}
            hint={t('plugin.service.register_hint')}
            testId="plugin-manager-service"
        >
            <form onSubmit={submit} className="grid gap-3 md:grid-cols-2" noValidate>
                <TextField
                    label={t('plugin.service.base_url')}
                    name="base_url"
                    value={form.data.base_url}
                    error={form.errors.base_url}
                    testId="plugin-manager-service-url"
                    onChange={(value) => form.setData('base_url', value)}
                />
                <TextField
                    label={t('plugin.service.secret')}
                    name="secret"
                    type="password"
                    autoComplete="off"
                    value={form.data.secret}
                    error={form.errors.secret}
                    testId="plugin-manager-service-secret"
                    onChange={(value) => form.setData('secret', value)}
                />
                <OwnPasswordField
                    id="service"
                    value={form.data.current_password}
                    hint={t('admin.own_password.service_hint')}
                    error={form.errors.current_password}
                    testId="plugin-manager-service-password"
                    onChange={(value) => form.setData('current_password', value)}
                />
                <div className="flex flex-wrap items-center justify-between gap-3 md:col-span-2">
                    <Checkbox
                        label={t('plugin.service.allow_private_network')}
                        name="allow_private_network"
                        checked={form.data.allow_private_network}
                        testId="plugin-manager-service-private"
                        onChange={(checked) => form.setData('allow_private_network', checked)}
                    />
                    <Button type="submit" busy={form.processing} testId="plugin-manager-service-submit">
                        {t('plugin.service.submit')}
                    </Button>
                </div>
            </form>
        </Card>
    );
}

/** Newer marketplace releases, updated from here; a bundled plugin comes with the next release of S-Cart. */
function UpdatesCard({
    updates,
    installs,
    url,
}: {
    updates: IndexProps['updates'];
    installs: boolean;
    url: (path: string) => string;
}) {
    const t = useT();
    const [busy, setBusy] = useState<string | null>(null);
    const post = (path: string, name: string) => {
        setBusy(name);
        router.post(url(path), {}, { preserveScroll: true, onFinish: () => setBusy(null) });
    };
    const notAsked = updates.error?.startsWith('marketplace_') ?? false;
    return (
        <Card
            title={t('plugin.update.title')}
            testId="plugin-manager-update"
            actions={
                <Button
                    variant="secondary"
                    busy={busy === 'check'}
                    testId="plugin-manager-update-check"
                    onClick={() => post('/extension/updates', 'check')}
                >
                    {t('plugin.update.check')}
                </Button>
            }
        >
            {updates.error ? (
                <p
                    className="text-sm text-amber-700 dark:text-amber-300"
                    role="status"
                    data-testid="plugin-manager-update-error"
                >
                    {t(notAsked ? `plugin.error.${updates.error}` : 'plugin.update.check_failed')}
                </p>
            ) : null}
            {updates.notices.length === 0 ? (
                updates.error ? null : (
                    <EmptyState
                        message={t(updates.checked_at === null ? 'plugin.update.never' : 'plugin.update.none')}
                        testId="plugin-manager-update-empty"
                    />
                )
            ) : (
                <ul className="space-y-2 text-sm">
                    {updates.notices.map((notice) => (
                        <li
                            key={`${notice.group}/${notice.key}`}
                            className="flex flex-wrap items-center gap-2"
                            data-testid="plugin-manager-update-item"
                            data-key={notice.key}
                        >
                            <span className="font-mono">{notice.key}</span> {notice.current} → {notice.available}
                            <UpdateAction
                                notice={notice}
                                installs={installs}
                                busy={busy !== null}
                                onUpdate={() =>
                                    post(
                                        `/extension/online/${slugOf(notice.group)}/${encodeURIComponent(notice.key)}/update`,
                                        notice.key,
                                    )
                                }
                            />
                            {notice.link ? (
                                <a
                                    className="text-brand-600 dark:text-brand-300 underline"
                                    href={notice.link}
                                    rel="noopener noreferrer"
                                    target="_blank"
                                >
                                    {t('plugin.update.product_page')}
                                </a>
                            ) : null}
                        </li>
                    ))}
                </ul>
            )}
        </Card>
    );
}

/** The update button of one notice, or why it cannot be updated from here. */
function UpdateAction({
    notice,
    installs,
    busy,
    onUpdate,
}: {
    notice: UpdateNotice;
    installs: boolean;
    busy: boolean;
    onUpdate: () => void;
}) {
    const t = useT();
    const reason = notice.bundled
        ? t('plugin.update.with_binary')
        : notice.support === 'unconfirmed'
          ? t('plugin.update.unconfirmed')
          : notice.blocked_below !== null
            ? t('plugin.update.blocked', { from: notice.blocked_below })
            : notice.license_needed
              ? t('plugin.update.needs_license')
              : !installs
                ? t('plugin.update.manual')
                : null;
    return reason !== null ? (
        <span className="text-xs text-gray-500 dark:text-gray-400" data-testid="plugin-manager-update-note">
            {reason}
        </span>
    ) : (
        <Button variant="secondary" busy={busy} testId="plugin-manager-update-run" onClick={onUpdate}>
            <span aria-hidden="true">{t('admin.extension.update')}</span>
            <span className="sr-only">
                {t('plugin.online.action_for', { action: t('admin.extension.update'), name: notice.key })}
            </span>
        </Button>
    );
}
