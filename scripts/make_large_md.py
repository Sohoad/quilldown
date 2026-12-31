"""Generate a large synthetic Markdown document for Quilldown performance checks.

Usage: python scripts/make_large_md.py [target_mb] [output]
"""
import sys
from pathlib import Path

target_mb = float(sys.argv[1]) if len(sys.argv) > 1 else 4.0
out = Path(sys.argv[2]) if len(sys.argv) > 2 else Path("large-sample.md")

sections = [
    "# Quilldown 大文档压力测试 {i}\n\n",
    "这是第 **{i}** 节。段落里混合中文与 English words，用来验证实时预览在长文档中的排版与滚动表现。"
    "> 引用：写作是一场长跑，工具应当安静可靠。\n\n",
    "## 小节 {i}.1 · 列表与任务\n\n",
    "- 无序列表项 A\n- 无序列表项 B，带 `inline code`\n  - 嵌套项\n- [x] 已完成任务\n- [ ] 待办任务\n\n",
    "1. 第一步：打开文件\n2. 第二步：编辑内容\n3. 第三步：查看右侧实时预览\n\n",
    "## 小节 {i}.2 · 表格\n\n",
    "| 指标 | 数值 | 说明 |\n| --- | --- | --- |\n| 章节 | {i} | 自动生成 |\n| 字数 | 约 300 | 中英文混合 |\n| 状态 | 正常 | 虚拟渲染 |\n\n",
    "## 小节 {i}.3 · 代码\n\n",
    "```rust\nfn section_{i}(input: &str) -> usize {{\n    input.lines().filter(|l| !l.trim().is_empty()).count()\n}}\n```\n\n",
    "> 提示：这是一段用于测试块级虚拟渲染的引用。\n\n",
    "[链接 {i}](https://github.com/Sohoad/quilldown)\n\n---\n\n",
]

buf = []
size = 0
limit = int(target_mb * 1024 * 1024)
i = 1
while size < limit:
    chunk = "".join(s.format(i=i) for s in sections)
    buf.append(chunk)
    size += len(chunk.encode("utf-8"))
    i += 1
out.write_text("".join(buf), encoding="utf-8")
print(f"wrote {out} ({out.stat().st_size / 1024 / 1024:.2f} MiB, {i - 1} sections)")
