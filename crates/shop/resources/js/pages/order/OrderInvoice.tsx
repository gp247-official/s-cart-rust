/**
 * Printable invoice of an order (`shop::order/OrderInvoice`, US-SADM-003): customer, address, lines with options and
 * slug, money in the order currency (S-Cart PHP `format/invoice`, other fee before the total). Only orders of the
 * administrator's stores (DO3).
 *
 * AI-DLC: unit shop-admin · story US-SADM-003
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-003
 * @aidlc-story US-SADM-order-attribute-slug
 * @aidlc-adr ADR-shop-admin-order-screen-composition
 */

import { buttonClass } from '@gp247-core/components/Button';
import { Icon } from '@gp247-core/components/Icon';
import { useT } from '@gp247-core/lib/i18n';
import { addressOf } from './OrderDetail';

type Option = { group: string; value: string; addPrice: string | null; slug: string | null };
type Props = {
    detail: {
        order: Parameters<typeof addressOf>[0] & {
            id: string;
            firstName: string;
            lastName: string | null;
            email: string | null;
            phone: string | null;
            currency: string;
            createdAt: string;
            comment: string | null;
            country: string | null;
        };
        lines: {
            id: string;
            sku: string;
            name: string;
            qty: string;
            price: string;
            totalPrice: string;
            attributes: Option[];
        }[];
        totals: { code: string; amount: string; value: string }[];
    };
};

/** Invoice page: a sheet of paper, so it stays black on white in dark mode too. */
export default function OrderInvoicePage({ detail }: Props) {
    const t = useT();
    const { order, lines, totals } = detail;
    return (
        <div className="min-h-screen bg-gray-100 p-4 sm:p-8 print:bg-white print:p-0">
            <main
                className="mx-auto max-w-3xl space-y-6 border border-gray-200 bg-white p-6 text-sm text-gray-900 sm:p-10 print:border-0 print:p-0"
                data-testid="shop-admin-order-invoice"
            >
                <header className="flex flex-wrap items-start justify-between gap-4">
                    <div>
                        <p className="text-gray-600">{t('order.invoice')}</p>
                        <h1 className="text-xl font-semibold wrap-anywhere">#{order.id}</h1>
                        <p className="text-gray-600">
                            {order.createdAt} · {order.currency}
                        </p>
                    </div>
                    <button
                        type="button"
                        className={buttonClass('primary', 'md', 'print:hidden')}
                        onClick={() => window.print()}
                        data-testid="shop-admin-order-invoice-print"
                    >
                        <Icon name="printer" className="size-4" />
                        {t('order.print')}
                    </button>
                </header>
                <section>
                    <h2 className="text-gray-600">{t('order.customer')}</h2>
                    <p className="text-base font-semibold">
                        {[order.firstName, order.lastName].filter(Boolean).join(' ')}
                    </p>
                    <p>{[addressOf(order), order.country].filter(Boolean).join(', ')}</p>
                    <p>{[order.phone, order.email].filter(Boolean).join(' · ')}</p>
                </section>
                <table className="w-full tabular-nums">
                    <thead>
                        <tr className="border-b-2 border-gray-900 text-left">
                            <th scope="col" className="py-2 pr-2">
                                {t('order.product')}
                            </th>
                            <th scope="col" className="py-2 pl-2 text-right">
                                {t('admin.order.qty')}
                            </th>
                            <th scope="col" className="py-2 pl-2 text-right">
                                {t('admin.order.price')}
                            </th>
                            <th scope="col" className="py-2 pl-2 text-right">
                                {t('order.total')}
                            </th>
                        </tr>
                    </thead>
                    <tbody>
                        {lines.map((line) => (
                            <tr key={line.id} className="border-b border-gray-200 align-top">
                                <td className="py-2 pr-2">
                                    <span className="font-semibold">{line.name}</span>
                                    <span className="block text-xs text-gray-600">{line.sku}</span>
                                    {line.attributes.map((o) => (
                                        <span key={o.group} className="block text-xs text-gray-600">
                                            {o.group}: {o.value}
                                            {o.addPrice ? ` (+${o.addPrice})` : ''}
                                            {o.slug ? ` (${o.slug})` : ''}
                                        </span>
                                    ))}
                                </td>
                                <td className="py-2 pl-2 text-right">{line.qty}</td>
                                <td className="py-2 pl-2 text-right">{line.price}</td>
                                <td className="py-2 pl-2 text-right">{line.totalPrice}</td>
                            </tr>
                        ))}
                    </tbody>
                </table>
                {/* WHY apart: a page may not be cut between the last line and what it all comes to. */}
                <div className="ml-auto w-full max-w-72 break-inside-avoid space-y-1 tabular-nums">
                    {totals.map((row) => (
                        <dl
                            key={row.code}
                            className={`flex justify-between gap-4 ${row.code === 'total' ? 'border-y border-gray-300 py-2 text-base font-bold' : ''}`}
                        >
                            <dt>{t(`order.totals.${row.code}`)}</dt>
                            <dd>
                                {row.code === 'discount' && row.value !== '0' ? '−' : ''}
                                {row.amount}
                            </dd>
                        </dl>
                    ))}
                </div>
                {order.comment ? (
                    <p className="border-t border-gray-200 pt-3 text-gray-700">
                        {t('order.note')}: {order.comment}
                    </p>
                ) : null}
            </main>
        </div>
    );
}
