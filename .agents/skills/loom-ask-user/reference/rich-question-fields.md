# Rich Question Fields

Load this reference when an Ask question includes formatted text, a Mermaid diagram, SVG, or an image.

## Question Properties

Each question retains the required prompt, context, and intent text fields. Optional display properties are helpText, mermaidContent, svgContent, imageUrl, and imageAlt. They do not change the answer type or become answer values. Optional display strings may be omitted, null, empty, or whitespace-only.

~~~json
{
  "prompt": "Choose **one** option",
  "context": "## Background\nA short explanation with a [reference](https://example.com/).",
  "intent": "Explain why this answer is needed.",
  "helpText": "- Check the current value\n- Describe any change",
  "mermaidContent": "flowchart TD\nA[Current] --> B{Keep it?}\nB -->|Yes| C((Done))",
  "svgContent": "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 120 40\"><rect x=\"2\" y=\"2\" width=\"116\" height=\"36\" rx=\"6\" fill=\"#e8eef7\" /></svg>",
  "imageUrl": "https://example.com/reference.png",
  "imageAlt": "Reference diagram"
}
~~~

The Rust contract accepts the optional display properties as strings or null.

## Markdown

**prompt** supports inline emphasis, inline code, and safe links. **context**, **intent**, and **helpText** support headings, paragraphs, emphasis, unordered and ordered lists, block quotes, fenced code, inline code, and links. Raw HTML is displayed as text. Links with unsafe schemes stay plain text; HTTP, HTTPS, mailto, and relative links are accepted.

## Mermaid

**mermaidContent** supports a deliberately limited flowchart grammar:

- Begin with flowchart or graph, followed by TD, TB, LR, RL, or BT.
- Use standalone node declarations or one edge per line.
- Node IDs start with an ASCII letter and may then contain letters, numbers, underscore, or hyphen.
- Shapes are [label] (rectangle), (label) (ellipse), ((label)) (double circle), and {label} (diamond).
- Edges are -->, ---, ==>, or -.->; optionally add an edge label as |label|.
- Full-line %% comments are ignored. Input is limited to 24,000 characters, 160 lines, and 80 nodes; node labels are limited to 100 characters and edge labels to 60.

For example, the following is accepted:

~~~text
flowchart TD
A[Start] --> B{Ready?}
B -->|Yes| C((Done))
~~~

Chained edges, subgraphs, styling directives, and other Mermaid diagram types are unsupported. Malformed or unsupported input omits the entire Mermaid block without blocking the question form. The renderer builds SVG using DOM text nodes; it does not execute Mermaid or insert user text as markup.

## SVG

**svgContent** is inline SVG markup, not a URL. It must be well-formed and use the SVG namespace. The source is limited to 300,000 characters. Allowed elements are svg, g, path, rect, circle, ellipse, line, polyline, polygon, text, tspan, title, and desc. Allowed attributes are viewBox, width, height, x, y, x1, x2, y1, y2, cx, cy, r, rx, ry, d, points, fill, stroke, stroke-width, stroke-linecap, stroke-linejoin, stroke-dasharray, fill-rule, opacity, fill-opacity, stroke-opacity, font-size, font-family, font-weight, text-anchor, dominant-baseline, and transform. Geometry and presentation values are restricted to numeric values or safe color tokens.

Scripts, event attributes, style, links, external references, embedded images, gradients, masks, clip paths, and unknown elements or attributes are rejected. If any SVG content is malformed or outside the allowlist, the whole SVG block is omitted. **imageAlt** supplies an accessible label for SVG and Mermaid output.

## Images

**imageUrl** accepts:

- HTTP or HTTPS URLs.
- Same-origin or relative URLs.
- file URLs such as file:///path/to/image.png.
- Base64 data:image URLs up to 4,000,000 characters for PNG, JPEG, GIF, WebP, AVIF, BMP, or X-icon images.

The connected form sets referrerPolicy to no-referrer. Offline copies omit HTTP(S) images and allow data and file URLs. Browser local-file restrictions can prevent a file URL from loading, especially in a connected form. An image that fails to load removes its block.

## Empty and Invalid Values

Empty values do not create a display block. Invalid Mermaid, SVG, or image URL values omit that visual block while leaving the rest of the question usable. **imageAlt** alone does not create a block.
