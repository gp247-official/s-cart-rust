import { describe, expect, it } from 'vite-plus/test';

import { losesMarkup, onlyPictures } from './richEditor';

describe('losesMarkup', () => {
    it('does not mind how things are written', () => {
        const same: [string, string][] = [
            ['<p>a</p><p>b</p>', '<p>a</p>\n<p>b</p>'],
            ['Just text<br>more', '<p>Just text<br>more</p>'],
            ['<P CLASS=lead>a</P>', '<p class="lead">a</p>'],
            [`<a href='/x?a=1&b=2'>x</a>`, '<a href="/x?a=1&amp;b=2">x</a>'],
            ['<b>x</b> <strike>y</strike>', '<strong>x</strong> <s>y</s>'],
            ['<span style="color: #ff0000;">x</span>', '<span style="color:rgb(255,0,0)">x</span>'],
            ['<video controls src="/a.mp4"></video>', '<p><video src="/a.mp4" controls="controls"></video></p>'],
            ['<p title="a &quot;b&quot;">x</p>', `<p title='a "b"'>x</p>`],
            ['<img src="/a.png"/>', '<img src="/a.png" alt="">'],
            ['<p></p>', '<p>\u00a0</p>'],
            ['<p>a<br></p>', '<p>a</p>'],
            [
                '<a href="/x" target="_blank" rel="nofollow">x</a>',
                '<a href="/x" target="_blank" rel="nofollow noopener">x</a>',
            ],
            ['1 < 2 and <3', '<p>1 &lt; 2 and &lt;3</p>'],
            ['', ''],
        ];
        for (const [original, edited] of same) {
            expect(losesMarkup(original, edited), original).toBe(false);
        }
    });

    it('notices a lost tag, attribute, comment or style', () => {
        const lost: [string, string][] = [
            ['<p>a</p><script>x()</script>', '<p>a</p>'],
            ['<p onclick="x()">a</p>', '<p>a</p>'],
            ['<div class="row"><div>a</div></div>', '<div class="row">a</div>'],
            ['<i class="fa"></i> Buy', '<p>Buy</p>'],
            ['<p style="color:red;margin:0">a</p>', '<p style="color:red">a</p>'],
            ['<!-- keep --><p>a</p>', '<p>a</p>'],
            ['<a href="javascript:x()">a</a>', '<a>a</a>'],
            ['<img src="a>b.png" alt="x">', '<img src="a>b.png">'],
            ['<iframe src="https://m.example"></iframe>', '<iframe src="https://m.example" sandbox=""></iframe>'],
            ['<button onclick="buy()" title="5"">x</button>', '<button title="5">x</button>'],
            ['<img src="a.png" alt="15"">', '<img src="a.png" alt="15">'],
            ['<?php echo 1 ?><p>a</p>', '<p>a</p>'],
            ['<p>a</p><!-- open', '<p>a</p>'],
            ['<a rel="nofollow ugc">x</a>', '<a rel="nofollow">x</a>'],
        ];
        for (const [original, edited] of lost) {
            expect(losesMarkup(original, edited), original).toBe(true);
        }
    });
});

describe('losesMarkup on hostile text', () => {
    it('answers at once', () => {
        const size = 200_000;
        for (const part of ['<', '<a', '<x y ', '<a "', '<a \'"', '<!--', '<br ', '<a href=', 'x', '<a b="c" ']) {
            const text = part.repeat(size / part.length);
            const start = performance.now();
            losesMarkup(text, '');
            losesMarkup(`<${text}`, text);
            expect(performance.now() - start, part).toBeLessThan(1500);
        }
    });
});

describe('onlyPictures', () => {
    const picture = { type: 'image/png' };
    it('refuses pictures and takes text that comes with one', () => {
        expect(onlyPictures({ files: [picture], types: ['Files'] })).toBe(true);
        expect(onlyPictures({ files: [picture], types: ['text/html', 'Files'] })).toBe(false);
        expect(onlyPictures({ files: [picture, { type: 'application/pdf' }], types: ['Files'] })).toBe(false);
        expect(onlyPictures({ files: [], types: ['text/plain'] })).toBe(false);
        expect(onlyPictures(null)).toBe(false);
    });
});
