/**
 * Server info (`core::system/ServerInfo`): the GP247 crates of the site at their release numbers, first and in a
 * fixed order so the owner can compare them with the release page, then the runtime the binary was built for.
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-server-info-gp247-versions
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-server-info-gp247-versions
 * @aidlc-story US-UI-009
 */

import AdminLayout from '../../layouts/AdminLayout';
import { useT } from '../../lib/i18n';

type PackageLine = { package: string; version: string };
type Runtime = { framework: string; os: string; arch: string };
type ServerInfoProps = { gp247: PackageLine[]; runtime: Runtime };

/** Server info page. */
export default function ServerInfo({ gp247, runtime }: ServerInfoProps) {
    const t = useT();
    const runtimeRows: [string, string][] = [
        ['admin.server_info_framework', runtime.framework],
        ['admin.server_info_os', runtime.os],
        ['admin.server_info_arch', runtime.arch],
    ];
    return (
        <AdminLayout titleKey="admin.server_info">
            <section
                className="rounded-lg border border-gray-200 bg-white p-6 dark:border-gray-700 dark:bg-gray-800"
                data-testid="admin-shell-server-info-gp247"
            >
                <h2 className="mb-3 font-semibold">{t('admin.server_info_gp247_title')}</h2>
                <dl className="divide-y divide-gray-100 text-sm dark:divide-gray-700">
                    {gp247.map((line) => (
                        <div
                            key={line.package}
                            className="flex justify-between py-2"
                            data-testid="admin-shell-server-info-gp247-row"
                            data-package={line.package}
                        >
                            <dt className="font-mono">{line.package}</dt>
                            <dd className="font-mono">{line.version}</dd>
                        </div>
                    ))}
                </dl>
                <p className="mt-3 text-xs text-gray-500 dark:text-gray-400">{t('admin.server_info_gp247_hint')}</p>
            </section>
            <section
                className="rounded-lg border border-gray-200 bg-white p-6 dark:border-gray-700 dark:bg-gray-800"
                data-testid="admin-shell-server-info-runtime"
            >
                <h2 className="mb-3 font-semibold">{t('admin.server_info_runtime')}</h2>
                <dl className="divide-y divide-gray-100 text-sm dark:divide-gray-700">
                    {runtimeRows.map(([label, value]) => (
                        <div key={label} className="flex justify-between py-2">
                            <dt>{t(label)}</dt>
                            <dd className="font-mono">{value}</dd>
                        </div>
                    ))}
                </dl>
            </section>
        </AdminLayout>
    );
}
