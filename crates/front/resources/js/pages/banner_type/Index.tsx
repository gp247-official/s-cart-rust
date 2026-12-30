/**
 * Banner types (`front::banner_type/Index`, US-FADM-001): codes a banner of the same store may carry.
 *
 * AI-DLC: unit front-admin · story US-FADM-001
 * @aidlc-unit front-admin
 * @aidlc-story US-FADM-001
 * @aidlc-story US-FADM-store-content-assignment
 */

import { CodeScreen, type CodeScreenProps } from '../../components/CodeScreen';

/** Banner types page. */
export default function BannerTypesPage(props: CodeScreenProps) {
    return <CodeScreen {...props} labels="admin.banner_type" testPrefix="front-admin-banner-type" />;
}
