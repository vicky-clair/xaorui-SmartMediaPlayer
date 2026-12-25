/**
 * 搜索关键词安全高亮组件：
 * 使用纯 React 节点切分渲染 `<mark>`，彻底杜绝 `dangerouslySetInnerHTML` 带来的 XSS 风险。
 */
import React from 'react';
import { splitHighlightSegments } from '../lib/search';

interface HighlightTextProps {
  text: string;
  terms?: string[];
}

export const HighlightText: React.FC<HighlightTextProps> = ({ text, terms }) => {
  if (!terms || terms.length === 0) return <>{text}</>;
  const segs = splitHighlightSegments(text, terms);
  if (segs.length === 1 && !segs[0].hit) return <>{text}</>;
  return (
    <>
      {segs.map((seg, i) =>
        seg.hit ? (
          <mark
            key={i}
            className="rounded bg-amber-400/25 px-0.5 text-inherit font-semibold"
          >
            {seg.text}
          </mark>
        ) : (
          <React.Fragment key={i}>{seg.text}</React.Fragment>
        ),
      )}
    </>
  );
};
