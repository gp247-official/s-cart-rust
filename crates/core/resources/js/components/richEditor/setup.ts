/**
 * Loads the rich text editor and says what it offers. This module and the library behind it are a file of their own,
 * which a browser only loads on a page with an editor.
 *
 * The toolbar holds what the storefront shows: of a style its cleaner keeps only the colors, the size and the
 * alignment of the text, and it drops frames, so there is no embedded video.
 *
 * AI-DLC: unit admin-shell · story US-UI-004
 * @aidlc-unit admin-shell
 * @aidlc-story US-UI-004
 * @aidlc-adr ADR-admin-shell-rich-editor
 */

import hugerte, { type Editor, type RawEditorOptions } from 'hugerte';
import 'hugerte/models/dom';
import 'hugerte/themes/silver';
import 'hugerte/icons/default';
import 'hugerte/skins/ui/oxide/skin.js';
import 'hugerte/skins/ui/oxide/content.js';
import 'hugerte/skins/ui/oxide-dark/skin.js';
import 'hugerte/skins/ui/oxide-dark/content.js';
import 'hugerte/skins/content/default/content.js';
import 'hugerte/skins/content/dark/content.js';
import 'hugerte/plugins/fullscreen';
import 'hugerte/plugins/image';
import 'hugerte/plugins/link';
import 'hugerte/plugins/lists';
import 'hugerte/plugins/table';
import type { Translate } from '../../lib/i18n';
import { onlyPictures } from '../../lib/richEditor';

export type { Editor };

/** Texts of the library by the key of their translation, below `admin.editor.`. */
const TEXTS: Readonly<Record<string, string>> = {
    'Rich Text Area': 'area',
    Undo: 'undo',
    Redo: 'redo',
    Blocks: 'blocks',
    'Block {0}': 'block_named',
    Paragraph: 'paragraph',
    'Heading 2': 'heading_2',
    'Heading 3': 'heading_3',
    'Heading 4': 'heading_4',
    'Heading 5': 'heading_5',
    Preformatted: 'preformatted',
    Bold: 'bold',
    Italic: 'italic',
    Underline: 'underline',
    Strikethrough: 'strikethrough',
    'Font size {0}': 'font_size_named',
    'Font sizes': 'font_sizes',
    'Align left': 'align_left',
    'Align center': 'align_center',
    'Align right': 'align_right',
    Justify: 'justify',
    'Text color': 'text_color',
    'Text color {0}': 'text_color_named',
    'Background color': 'background_color',
    'Background color {0}': 'background_color_named',
    '{0} menu': 'opens_menu',
    'Remove color': 'remove_color',
    'Custom color': 'custom_color',
    'Color Picker': 'custom_color',
    'Color swatch': 'color_swatch',
    'Red component': 'red_component',
    'Green component': 'green_component',
    'Blue component': 'blue_component',
    'Hex color code': 'hex_code',
    'Range 0 to 255': 'color_range',
    'Invalid hex color code: {0}': 'hex_refused',
    'Invalid input': 'invalid_input',
    'Bullet list': 'bullet_list',
    'Numbered list': 'numbered_list',
    Blockquote: 'blockquote',
    'Clear formatting': 'clear_formatting',
    Fullscreen: 'fullscreen',
    Resize: 'resize',
    'Press the Up and Down arrow keys to resize the editor.': 'resize_help',
    'Reveal or hide additional toolbar items': 'more',
    'Insert/edit link': 'link',
    'Insert/Edit Link': 'link',
    'Insert/edit image': 'image',
    'Insert/Edit Image': 'image',
    URL: 'url',
    'Text to display': 'link_text',
    'Open link in...': 'link_target',
    'Current window': 'same_window',
    'New window': 'new_window',
    Source: 'source',
    'Browse files': 'browse',
    'Alternative description': 'alt',
    'Constrain proportions': 'proportions',
    Width: 'width',
    Height: 'height',
    Save: 'save',
    Cancel: 'cancel',
    Close: 'close',
    OK: 'ok',
    Yes: 'yes',
    No: 'no',
    'Dropped file type is not supported': 'file_refused',
    'Insert table': 'insert_table',
    'Delete table': 'delete_table',
    'Insert row before': 'row_before',
    'Insert row after': 'row_after',
    'Delete row': 'delete_row',
    'Insert column before': 'column_before',
    'Insert column after': 'column_after',
    'Delete column': 'delete_column',
    '{0} columns, {1} rows': 'table_size',
    'The URL you entered seems to be an external link. Do you want to add the required https:// prefix?': 'add_https',
    'The URL you entered seems to be an email address. Do you want to add the required mailto: prefix?': 'add_mailto',
};

/** What the component of the page does for the editor. */
export type EditorPorts = {
    /** The editor exists, though it is not ready yet; whoever goes away removes it. */
    onCreated: (editor: Editor) => void;
    /** The editor holds `html` now, and nobody has changed it yet. */
    onReady: (editor: Editor, html: string) => void;
    /** Somebody changed the content. After undoing every change it is the original again, not the editor's copy. */
    onEdit: (html: string) => void;
    /** Opens the media library; the address chosen goes to `done`. Returns why it cannot be opened, if so. */
    onPickImage: (done: (url: string) => void) => string | null;
};

export type EditorSettings = EditorPorts & {
    target: HTMLTextAreaElement;
    /** The content as it is stored. */
    original: string;
    label: string;
    language: string;
    dark: boolean;
    t: Translate;
    /** Whether the administrator may open the media library. */
    mayBrowse: boolean;
};

/** `text` as HTML shows it. */
function escapeHtml(text: string): string {
    const entities: Record<string, string> = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' };
    return text.replace(/[&<>"']/g, (character) => entities[character]);
}

/** The content of `editor` as it is saved. */
export function contentOf(editor: Editor): string {
    return editor.getContent();
}

/** Pause in typing after which the page learns of the change, in milliseconds: long content takes time to read. */
const TYPING_PAUSE = 200;
/** Time the refusal of a picture stays, in milliseconds. */
const NOTICE_TIME = 10_000;

/** Blocks whose text can be aligned. */
const ALIGNED = 'p,h1,h2,h3,h4,h5,h6,td,th,div,ul,ol,li,pre,blockquote,figure,figcaption';

/**
 * The format aligning the text of a block to `side`.
 *
 * WHY not the one of the library: it lets a picture float, which the storefront does not keep. This one aligns the block
 * the picture stands in.
 */
const aligned = (side: string) => ({ selector: ALIGNED, styles: { textAlign: side }, inherit: false });

/** What the editor is set to, apart from the page it stands on. */
const OPTIONS: RawEditorOptions = {
    plugins: 'fullscreen image link lists table',
    toolbar:
        'undo redo | blocks fontsize | bold italic underline strikethrough | forecolor backcolor | alignleft aligncenter alignright alignjustify | bullist numlist blockquote | link image inserttable | removeformat fullscreen',
    // WHY: with a second row, links and pictures stay in sight in a narrow form.
    toolbar_mode: 'wrap',
    // WHY: on a phone the library would have the toolbar scrolled sideways, which hides most of it.
    mobile: { toolbar_mode: 'sliding' },
    menubar: false,
    contextmenu: false,
    branding: false,
    elementpath: false,
    height: 420,
    min_height: 240,
    browser_spellcheck: true,
    block_formats: 'Paragraph=p;Heading 2=h2;Heading 3=h3;Heading 4=h4;Heading 5=h5;Preformatted=pre',
    color_cols: 6,
    font_size_formats: '12px 14px 16px 18px 20px 24px 28px 32px 36px 48px',
    formats: {
        // WHY tags: the storefront drops a line written as a style.
        underline: { inline: 'u', exact: true },
        strikethrough: { inline: 's', exact: true },
        alignleft: aligned('left'),
        aligncenter: aligned('center'),
        alignright: aligned('right'),
        alignjustify: aligned('justify'),
    },
    // WHY: letters with accents stay as typed, and addresses stay as chosen.
    entity_encoding: 'raw',
    convert_urls: false,
    // WHY: icons are empty tags with a class, which the editor would drop.
    extended_valid_elements:
        'i[class|style|title|aria-hidden|role],span[class|id|style|title|lang|dir|aria-hidden|role]',
    // WHY none of these: the editor stands in the admin area, where a form of the content would be sent with the rights of
    // whoever clicks in it, and a frame could take the page elsewhere. Content with them is edited as source.
    invalid_elements:
        'script,style,form,input,button,select,textarea,option,optgroup,fieldset,datalist,output,iframe,object,embed',
    // A second barrier, in the frame the content is shown in.
    content_security_policy:
        "default-src 'none'; img-src * data: blob:; media-src *; font-src *; style-src 'unsafe-inline' 'self'; form-action 'none'; base-uri 'none'",
    sandbox_iframes: true,
    paste_data_images: false,
    object_resizing: 'img',
    link_title: false,
    link_default_protocol: 'https',
    image_description: true,
    file_picker_types: 'image',
    table_toolbar:
        'tableinsertrowbefore tableinsertrowafter tabledeleterow | tableinsertcolbefore tableinsertcolafter tabledeletecol | tabledelete',
    table_default_attributes: { class: 'table' },
    table_default_styles: {},
    table_sizing_mode: 'responsive',
    table_use_colgroups: false,
    table_resize_bars: false,
};

/**
 * Colors offered for the text: each reads on white, apart from white itself, which is for a dark background.
 *
 * WHY in capitals: the library finds the name of a color by its value written so.
 */
const TEXT_COLORS = {
    black: '#1B1B1C',
    gray: '#5D5D62',
    dark_red: '#9E0B0F',
    red: '#D92D20',
    orange: '#B54708',
    brown: '#7A4B1E',
    green: '#107C41',
    teal: '#0E7490',
    blue: '#1D4ED8',
    purple: '#6D28D9',
    pink: '#BE185D',
    white: '#FFFFFF',
} as const;

/** Colors offered behind the text: light ones for dark text, and three for white text. */
const BACKGROUND_COLORS = {
    light_yellow: '#FEF08A',
    light_orange: '#FED7AA',
    light_pink: '#FBCFE8',
    light_purple: '#DDD6FE',
    light_blue: '#BFDBFE',
    light_green: '#BBF7D0',
    light_gray: '#E5E7EB',
    yellow: '#FFD43B',
    white: '#FFFFFF',
    dark_red: '#9E0B0F',
    blue: '#1D4ED8',
    black: '#1B1B1C',
} as const;

/** `colors` as the library takes them: value and name in turn. */
function colorMap(colors: Readonly<Record<string, string>>, t: Translate): string[] {
    return Object.entries(colors).flatMap(([name, value]) => [value, t(`admin.editor.color.${name}`)]);
}

/** Adds the button inserting a table; the library's own menu also offers colours and borders, which are not kept. */
function addTableButton(editor: Editor, t: Translate): void {
    editor.ui.registry.addMenuButton('inserttable', {
        icon: 'table',
        tooltip: t('admin.editor.insert_table'),
        fetch: (show) =>
            show([
                {
                    type: 'fancymenuitem',
                    fancytype: 'inserttable',
                    onAction: ({ numRows, numColumns }: { numRows: number; numColumns: number }) =>
                        editor.execCommand('mceInsertTable', false, { rows: numRows, columns: numColumns }),
                },
            ]),
    });
}

/**
 * Turns `target` into an editor.
 *
 * AI-DLC: unit admin-shell · story US-UI-004
 */
export async function createEditor(settings: EditorSettings): Promise<Editor | undefined> {
    const { target, original, label, language, dark, t, onCreated, onReady, onEdit, onPickImage } = settings;
    hugerte.addI18n(
        language,
        Object.fromEntries(Object.entries(TEXTS).map(([text, key]) => [text, t(`admin.editor.${key}`)])),
    );
    let made: Editor | undefined;
    const pickImage = (done: (url: string) => void) => {
        const refusal = onPickImage((url) => done(url));
        if (refusal) {
            made?.windowManager.alert(refusal);
        }
    };
    const editors = await hugerte.init({
        ...OPTIONS,
        color_map_foreground: colorMap(TEXT_COLORS, t),
        color_map_background: colorMap(BACKGROUND_COLORS, t),
        // WHY one of the colors above: the button says its name, and one click on it shows.
        color_default_foreground: TEXT_COLORS.dark_red,
        color_default_background: BACKGROUND_COLORS.light_yellow,
        target,
        language,
        // WHY escaped: the library writes it into the frame as HTML.
        iframe_aria_text: escapeHtml(label),
        // WHY an address that is none: this is how the library names the skins bundled with it.
        skin_url: dark ? 'dark' : 'default',
        content_css: dark ? 'dark' : 'default',
        ...(settings.mayBrowse ? { file_picker_callback: pickImage } : {}),
        setup: (editor) => {
            made = editor;
            onCreated(editor);
            addTableButton(editor, t);
            let untouched = '';
            let last = '';
            let pause: ReturnType<typeof setTimeout> | undefined;
            const tell = () => {
                clearTimeout(pause);
                pause = undefined;
                const html = contentOf(editor);
                // WHY compared: moving the cursor leaves the content as it was.
                if (html !== last) {
                    last = html;
                    onEdit(html === untouched ? original : html);
                }
            };
            const tellWaiting = () => {
                if (pause !== undefined) {
                    tell();
                }
            };
            editor.on('init', () => {
                untouched = contentOf(editor);
                last = untouched;
                // WHY the window too: the editor hears of a lost focus only a moment later, and Save may come first.
                editor.getWin().addEventListener('blur', tellWaiting);
                onReady(editor, untouched);
            });
            editor.on('input', () => {
                clearTimeout(pause);
                pause = setTimeout(tell, TYPING_PAUSE);
            });
            editor.on('change undo redo', tell);
            editor.on('blur remove', tellWaiting);
            const refuse = (carried: DataTransfer | null, event: Event) => {
                if (onlyPictures(carried)) {
                    event.preventDefault();
                    event.stopImmediatePropagation();
                    editor.notificationManager.open({
                        text: t('admin.editor.picture_refused'),
                        type: 'warning',
                        timeout: NOTICE_TIME,
                    });
                }
            };
            editor.on('paste', (event) => refuse(event.clipboardData, event), true);
            editor.on('drop', (event) => refuse(event.dataTransfer, event), true);
        },
    });
    return editors[0];
}
