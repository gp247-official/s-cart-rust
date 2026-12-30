/**
 * Link groups (`front::link_group/Index`, US-FADM-003): the menus a link of the same store may sit in.
 *
 * AI-DLC: unit front-admin · story US-FADM-003
 * @aidlc-unit front-admin
 * @aidlc-story US-FADM-003
 * @aidlc-story US-FADM-store-content-assignment
 */

import { CodeScreen, type CodeScreenProps } from '../../components/CodeScreen';

/** Link groups page. */
export default function LinkGroupsPage(props: CodeScreenProps) {
    return <CodeScreen {...props} labels="admin.link_group" testPrefix="front-admin-link-group" />;
}
