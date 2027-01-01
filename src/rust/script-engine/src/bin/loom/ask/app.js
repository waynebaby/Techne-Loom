(() => {
  'use strict';
  const SVG_NS = 'http://www.w3.org/2000/svg';
  const SAFE_SVG_ELEMENTS = new Set([
    'svg', 'g', 'path', 'rect', 'circle', 'ellipse', 'line', 'polyline',
    'polygon', 'text', 'tspan', 'title', 'desc'
  ]);
  const SAFE_SVG_ATTRIBUTES = new Set([
    'viewBox', 'width', 'height', 'x', 'y', 'x1', 'x2', 'y1', 'y2',
    'cx', 'cy', 'r', 'rx', 'ry', 'd', 'points', 'fill', 'stroke',
    'stroke-width', 'stroke-linecap', 'stroke-linejoin', 'stroke-dasharray',
    'fill-rule', 'opacity', 'fill-opacity', 'stroke-opacity', 'font-size',
    'font-family', 'font-weight', 'text-anchor', 'dominant-baseline', 'transform'
  ]);
  let svgSequence = 0;

  const element = (tag, text) => {
    const node = document.createElement(tag);
    if (text !== undefined) node.textContent = text;
    return node;
  };
  const svgElement = (tag, attributes = {}, text) => {
    const node = document.createElementNS(SVG_NS, tag);
    for (const [name, value] of Object.entries(attributes)) node.setAttribute(name, String(value));
    if (text !== undefined) node.textContent = text;
    return node;
  };
  const appendInlineMarkdown = (parent, source) => {
    const tick = String.fromCharCode(96);
    const pattern = new RegExp(
      '\\[([^\\]\\n]+)\\]\\(([^\\s)]+)\\)|' + tick + '([^' + tick + '\\n]+)' + tick +
      '|\\*\\*([^*\\n]+)\\*\\*|__([^_\\n]+)__|\\*([^*\\n]+)\\*|_([^_\\n]+)_', 'g');
    const text = String(source ?? '');
    let offset = 0;
    for (const match of text.matchAll(pattern)) {
      if (match.index > offset) parent.append(document.createTextNode(text.slice(offset, match.index)));
      if (match[1] !== undefined) {
        const href = safeMarkdownHref(match[2]);
        if (href) {
          const link = element('a');
          link.href = href;
          appendInlineMarkdown(link, match[1]);
          parent.append(link);
        } else {
          parent.append(document.createTextNode(match[0]));
        }
      } else if (match[3] !== undefined) {
        parent.append(element('code', match[3]));
      } else if (match[4] !== undefined || match[5] !== undefined) {
        const strong = element('strong');
        appendInlineMarkdown(strong, match[4] ?? match[5]);
        parent.append(strong);
      } else {
        const emphasis = element('em');
        appendInlineMarkdown(emphasis, match[6] ?? match[7]);
        parent.append(emphasis);
      }
      offset = match.index + match[0].length;
    }
    if (offset < text.length) parent.append(document.createTextNode(text.slice(offset)));
  };
  const safeMarkdownHref = value => {
    const href = String(value ?? '').trim();
    if (!href || /[\u0000-\u001f\u007f]/.test(href)) return null;
    if (!/^[a-z][a-z0-9+.-]*:/i.test(href)) return href;
    try {
      const protocol = new URL(href, location.href).protocol.toLowerCase();
      return protocol === 'http:' || protocol === 'https:' || protocol === 'mailto:' ? href : null;
    } catch {
      return null;
    }
  };
  const markdownBlockStart = line =>
    line.trimStart().startsWith(String.fromCharCode(96).repeat(3)) ||
    /^\s{0,3}(?:#{1,6}\s+|>|(?:[-+*]|\d+[.)])\s+|(?:---+|\*\*\*+|___+)\s*$)/.test(line);
  const appendMarkdown = (parent, source) => {
    const lines = String(source ?? '').replace(/\r\n?/g, '\n').split('\n');
    const fence = String.fromCharCode(96).repeat(3);
    let index = 0;
    while (index < lines.length) {
      const line = lines[index];
      if (!line.trim()) {
        index++;
        continue;
      }
      if (line.trimStart().startsWith(fence)) {
        const body = [];
        index++;
        while (index < lines.length && !lines[index].trimStart().startsWith(fence)) body.push(lines[index++]);
        if (index < lines.length) index++;
        const pre = element('pre');
        pre.append(element('code', body.join('\n')));
        parent.append(pre);
        continue;
      }
      const heading = /^\s{0,3}(#{1,6})\s+(.+?)\s*#*\s*$/.exec(line);
      if (heading) {
        const node = element('h' + heading[1].length);
        appendInlineMarkdown(node, heading[2]);
        parent.append(node);
        index++;
        continue;
      }
      if (/^\s{0,3}(?:---+|\*\*\*+|___+)\s*$/.test(line)) {
        parent.append(element('hr'));
        index++;
        continue;
      }
      if (/^\s{0,3}>/.test(line)) {
        const quote = [];
        while (index < lines.length && /^\s{0,3}>/.test(lines[index])) {
          quote.push(lines[index++].replace(/^\s{0,3}>\s?/, ''));
        }
        const blockquote = element('blockquote');
        appendMarkdown(blockquote, quote.join('\n'));
        parent.append(blockquote);
        continue;
      }
      const listItem = /^\s{0,3}([-+*]|\d+[.)])\s+(.+)$/.exec(line);
      if (listItem) {
        const ordered = /^\d/.test(listItem[1]);
        const list = element(ordered ? 'ol' : 'ul');
        while (index < lines.length) {
          const item = /^\s{0,3}([-+*]|\d+[.)])\s+(.+)$/.exec(lines[index]);
          if (!item || /^\d/.test(item[1]) !== ordered) break;
          const li = element('li');
          appendInlineMarkdown(li, item[2]);
          list.append(li);
          index++;
        }
        parent.append(list);
        continue;
      }
      const paragraph = [line.trim()];
      index++;
      while (index < lines.length && lines[index].trim() && !markdownBlockStart(lines[index])) {
        paragraph.push(lines[index++].trim());
      }
      const p = element('p');
      appendInlineMarkdown(p, paragraph.join(' '));
      parent.append(p);
    }
    return parent;
  };
  const renderMarkdown = (value, className) => {
    if (typeof value !== 'string' || !value.trim()) return null;
    const root = element('div');
    root.className = className || 'rich-text';
    appendMarkdown(root, value);
    return root;
  };
  const parseMermaidNode = (line, start) => {
    const rest = line.slice(start);
    const idMatch = /^([A-Za-z][A-Za-z0-9_-]{0,39})/.exec(rest);
    if (!idMatch) return null;
    const node = {id: idMatch[1], label: idMatch[1], shape: 'rect', explicit: false};
    let end = start + idMatch[0].length;
    const tail = line.slice(end);
    let open;
    let close;
    let shape;
    if (tail.startsWith('((')) {
      open = 2; close = '))'; shape = 'doubleCircle';
    } else if (tail.startsWith('[')) {
      open = 1; close = ']'; shape = 'rect';
    } else if (tail.startsWith('(')) {
      open = 1; close = ')'; shape = 'ellipse';
    } else if (tail.startsWith('{')) {
      open = 1; close = '}'; shape = 'diamond';
    }
    if (open !== undefined) {
      const labelStart = end + open;
      const closeAt = line.indexOf(close, labelStart);
      if (closeAt < 0) return null;
      const label = line.slice(labelStart, closeAt).trim();
      if (!label || label.length > 100 || /[\r\n]/.test(label)) return null;
      node.label = label;
      node.shape = shape;
      node.explicit = true;
      end = closeAt + close.length;
    }
    return {node, end};
  };
  const parseMermaid = source => {
    if (typeof source !== 'string' || !source.trim() || source.length > 24000) return null;
    const lines = source.replace(/\r\n?/g, '\n').split('\n');
    if (lines.length > 160) return null;
    const first = lines.shift().trim();
    const header = /^(?:flowchart|graph)\s+(TD|TB|LR|RL|BT)\s*$/i.exec(first);
    if (!header) return null;
    const graph = {direction: header[1].toUpperCase(), nodes: [], byId: new Map(), edges: []};
    const addNode = candidate => {
      const existing = graph.byId.get(candidate.id);
      if (existing) {
        if (existing.explicit && candidate.explicit &&
            (existing.label !== candidate.label || existing.shape !== candidate.shape)) return false;
        if (candidate.explicit) Object.assign(existing, candidate);
        return true;
      }
      if (graph.nodes.length >= 80) return false;
      graph.nodes.push(candidate);
      graph.byId.set(candidate.id, candidate);
      return true;
    };
    for (const raw of lines) {
      const line = raw.trim();
      if (!line || line.startsWith('%%')) continue;
      const firstNode = parseMermaidNode(line, 0);
      if (!firstNode || !addNode(firstNode.node)) return null;
      let cursor = firstNode.end;
      while (/\s/.test(line[cursor] || '')) cursor++;
      if (cursor === line.length) continue;
      const edgeMatch = /^(?:-.->|-->|---|==>)/.exec(line.slice(cursor));
      if (!edgeMatch) return null;
      const edgeType = edgeMatch[0];
      cursor += edgeType.length;
      while (/\s/.test(line[cursor] || '')) cursor++;
      let edgeLabel = '';
      if (line[cursor] === '|') {
        const labelEnd = line.indexOf('|', cursor + 1);
        if (labelEnd < 0) return null;
        edgeLabel = line.slice(cursor + 1, labelEnd).trim();
        if (edgeLabel.length > 60) return null;
        cursor = labelEnd + 1;
        while (/\s/.test(line[cursor] || '')) cursor++;
      }
      const next = parseMermaidNode(line, cursor);
      if (!next || !addNode(next.node)) return null;
      cursor = next.end;
      while (/\s/.test(line[cursor] || '')) cursor++;
      if (cursor !== line.length) return null;
      graph.edges.push({from: firstNode.node.id, to: next.node.id, type: edgeType, label: edgeLabel});
    }
    return graph.nodes.length ? graph : null;
  };
  const mermaidPositions = graph => {
    const indegree = new Map(graph.nodes.map(node => [node.id, 0]));
    const rank = new Map(graph.nodes.map(node => [node.id, 0]));
    for (const edge of graph.edges) indegree.set(edge.to, indegree.get(edge.to) + 1);
    const queue = graph.nodes.filter(node => indegree.get(node.id) === 0).map(node => node.id);
    let visited = 0;
    while (queue.length) {
      const from = queue.shift();
      visited++;
      for (const edge of graph.edges.filter(item => item.from === from)) {
        rank.set(edge.to, Math.max(rank.get(edge.to), rank.get(from) + 1));
        indegree.set(edge.to, indegree.get(edge.to) - 1);
        if (indegree.get(edge.to) === 0) queue.push(edge.to);
      }
    }
    if (visited !== graph.nodes.length) graph.nodes.forEach((node, index) => rank.set(node.id, index));
    const byRank = new Map();
    for (const node of graph.nodes) {
      const key = rank.get(node.id);
      if (!byRank.has(key)) byRank.set(key, []);
      byRank.get(key).push(node);
    }
    const vertical = graph.direction === 'TD' || graph.direction === 'TB' || graph.direction === 'BT';
    const positions = new Map();
    for (const [key, nodes] of byRank) {
      nodes.forEach((node, index) => {
        const cross = (index - (nodes.length - 1) / 2) * 190;
        if (vertical) {
          const row = graph.direction === 'BT' ? byRank.size - key - 1 : key;
          positions.set(node.id, {x: 270 + cross, y: 60 + row * 130});
        } else {
          const column = graph.direction === 'RL' ? byRank.size - key - 1 : key;
          positions.set(node.id, {x: 85 + column * 200, y: 180 + cross});
        }
      });
    }
    return {positions, vertical};
  };
  const wrapMermaidLabel = label => {
    const words = label.split(/\s+/);
    const lines = [];
    let current = '';
    for (const word of words) {
      if (current && (current.length + word.length + 1 > 18 || lines.length >= 3)) {
        lines.push(current);
        current = word.slice(0, 24);
      } else {
        current = current ? current + ' ' + word : word.slice(0, 24);
      }
    }
    if (current) lines.push(current);
    return lines.slice(0, 4);
  };
  const renderMermaid = (source, alt) => {
    const graph = parseMermaid(source);
    if (!graph) return null;
    const {positions} = mermaidPositions(graph);
    const points = [...positions.values()];
    const width = Math.max(420, ...points.map(point => point.x + 100));
    const height = Math.max(260, ...points.map(point => point.y + 65));
    const root = element('div');
    root.className = 'ask-visual ask-mermaid';
    const svg = svgElement('svg', {
      viewBox: '0 0 ' + width + ' ' + height,
      role: 'img',
      'aria-label': alt || 'Mermaid flowchart'
    });
    const markerId = 'ask-arrow-' + (++svgSequence);
    const defs = svgElement('defs');
    const marker = svgElement('marker', {
      id: markerId, markerWidth: 8, markerHeight: 8, refX: 7, refY: 4,
      orient: 'auto', markerUnits: 'strokeWidth'
    });
    marker.append(svgElement('path', {d: 'M0 0 L8 4 L0 8 z', fill: '#4b6074'}));
    defs.append(marker);
    svg.append(defs);
    for (const edge of graph.edges) {
      const from = positions.get(edge.from);
      const to = positions.get(edge.to);
      const line = svgElement('line', {
        x1: from.x, y1: from.y, x2: to.x, y2: to.y,
        stroke: '#4b6074', 'stroke-width': edge.type === '==>' ? 3 : 1.6
      });
      if (edge.type === '-.->') line.setAttribute('stroke-dasharray', '6 4');
      if (edge.type !== '---') line.setAttribute('marker-end', 'url(#' + markerId + ')');
      svg.append(line);
      if (edge.label) {
        svg.append(svgElement('text', {
          x: (from.x + to.x) / 2, y: (from.y + to.y) / 2 - 5,
          'text-anchor': 'middle', 'font-size': 12, fill: '#263746'
        }, edge.label));
      }
    }
    for (const node of graph.nodes) {
      const point = positions.get(node.id);
      const lines = wrapMermaidLabel(node.label);
      const boxWidth = node.shape === 'diamond' ? 150 : node.shape === 'doubleCircle' ? 94 : 156;
      const boxHeight = node.shape === 'diamond' ? 84 : node.shape === 'doubleCircle' ? 78 : 62;
      if (node.shape === 'diamond') {
        svg.append(svgElement('polygon', {
          points: point.x + ',' + (point.y - boxHeight / 2) + ' ' +
            (point.x + boxWidth / 2) + ',' + point.y + ' ' +
            point.x + ',' + (point.y + boxHeight / 2) + ' ' +
            (point.x - boxWidth / 2) + ',' + point.y,
          fill: '#eef3f8', stroke: '#536d86', 'stroke-width': 1.5
        }));
      } else if (node.shape === 'ellipse' || node.shape === 'doubleCircle') {
        svg.append(svgElement('ellipse', {
          cx: point.x, cy: point.y, rx: boxWidth / 2, ry: boxHeight / 2,
          fill: '#eef3f8', stroke: '#536d86', 'stroke-width': 1.5
        }));
        if (node.shape === 'doubleCircle') {
          svg.append(svgElement('ellipse', {
            cx: point.x, cy: point.y, rx: boxWidth / 2 - 5, ry: boxHeight / 2 - 5,
            fill: 'none', stroke: '#536d86', 'stroke-width': 1
          }));
        }
      } else {
        svg.append(svgElement('rect', {
          x: point.x - boxWidth / 2, y: point.y - boxHeight / 2,
          width: boxWidth, height: boxHeight, rx: 8,
          fill: '#eef3f8', stroke: '#536d86', 'stroke-width': 1.5
        }));
      }
      const text = svgElement('text', {
        x: point.x, y: point.y - (lines.length - 1) * 8,
        'text-anchor': 'middle', 'font-size': 14, fill: '#1d2733'
      });
      lines.forEach((line, index) => {
        text.append(svgElement('tspan', {x: point.x, dy: index === 0 ? 0 : 16}, line));
      });
      svg.append(text);
    }
    root.append(svg);
    return root;
  };
  const safeSvgAttribute = (name, value) => {
    if (!SAFE_SVG_ATTRIBUTES.has(name) || value.length > 12000 || /[<>]/.test(value)) return false;
    if (['fill', 'stroke'].includes(name)) {
      return /^(?:none|currentColor|transparent|#[0-9a-f]{3,8}|[a-z]{1,20}|rgba?\([0-9.,% +\-]+\))$/i.test(value);
    }
    if (name === 'font-family') return /^[A-Za-z0-9 ,_-]{1,80}$/.test(value);
    if (name === 'stroke-linecap') return /^(?:butt|round|square)$/.test(value);
    if (name === 'stroke-linejoin') return /^(?:miter|round|bevel)$/.test(value);
    if (name === 'fill-rule') return /^(?:nonzero|evenodd)$/.test(value);
    if (name === 'text-anchor') return /^(?:start|middle|end)$/.test(value);
    if (name === 'dominant-baseline') return /^(?:auto|middle|central|hanging|text-bottom|text-top)$/.test(value);
    if (name === 'font-weight') return /^(?:normal|bold|[1-9]00)$/.test(value);
    if (name === 'd') return /^[MmZzLlHhVvCcSsQqTtAa0-9eE+.,\s-]+$/.test(value);
    if (name === 'points' || name === 'viewBox' || name === 'stroke-dasharray') {
      return /^[0-9eE+.,\s-]+$/.test(value);
    }
    if (name === 'transform') {
      return /^(?:(?:matrix|translate|scale|rotate|skewX|skewY)\s*\([0-9eE+.,\s-]*\)\s*)+$/i.test(value);
    }
    if (['width', 'height', 'x', 'y', 'x1', 'x2', 'y1', 'y2', 'cx', 'cy', 'r', 'rx', 'ry',
      'stroke-width', 'opacity', 'fill-opacity', 'stroke-opacity', 'font-size'].includes(name)) {
      return /^[0-9eE+.-]+(?:px|%)?$/.test(value);
    }
    return false;
  };
  const sanitizeSvgNode = (source, root = false) => {
    if (source.nodeType !== 1) return null;
    const tag = source.localName;
    if (!SAFE_SVG_ELEMENTS.has(tag) || source.namespaceURI !== SVG_NS || (root && tag !== 'svg')) return null;
    const target = document.createElementNS(SVG_NS, tag);
    for (const attribute of [...source.attributes]) {
      if (attribute.name === 'xmlns' && root && attribute.value === SVG_NS) continue;
      if (!safeSvgAttribute(attribute.name, attribute.value)) return null;
      target.setAttribute(attribute.name, attribute.value);
    }
    for (const child of [...source.childNodes]) {
      if (child.nodeType === 1) {
        const cleanChild = sanitizeSvgNode(child);
        if (!cleanChild) return null;
        target.append(cleanChild);
      } else if (child.nodeType === 3) {
        if (['text', 'tspan', 'title', 'desc'].includes(tag)) {
          target.append(document.createTextNode(child.nodeValue));
        } else if (child.nodeValue.trim()) {
          return null;
        }
      }
    }
    return target;
  };
  const renderSvg = (source, alt) => {
    if (typeof source !== 'string' || !source.trim() || source.length > 300000 ||
        /<!DOCTYPE|<!ENTITY/i.test(source) || typeof DOMParser === 'undefined') return null;
    try {
      const parsed = new DOMParser().parseFromString(source, 'image/svg+xml');
      if (parsed.querySelector('parsererror')) return null;
      const clean = sanitizeSvgNode(parsed.documentElement, true);
      if (!clean) return null;
      clean.setAttribute('role', 'img');
      clean.setAttribute('aria-label', alt || 'SVG illustration');
      const root = element('div');
      root.className = 'ask-visual ask-svg';
      root.append(clean);
      return root;
    } catch {
      return null;
    }
  };
  const parseImageUrl = value => {
    if (typeof value !== 'string' || !value.trim() || value.length > 4_000_000) return null;
    const raw = value.trim();
    if (/^data:image\/(?:png|jpe?g|gif|webp|avif|bmp|x-icon);base64,[a-z0-9+/]+={0,2}$/i.test(raw)) {
      return raw;
    }
    try {
      const url = new URL(raw, location.href);
      return ['http:', 'https:', 'file:'].includes(url.protocol.toLowerCase()) ? url.href : null;
    } catch {
      return null;
    }
  };
  const renderImage = (value, alt, offline) => {
    const url = parseImageUrl(value);
    if (!url || (offline && /^https?:/i.test(url))) return null;
    const root = element('div');
    root.className = 'ask-visual ask-image';
    const image = element('img');
    image.alt = alt || 'Question reference image';
    image.referrerPolicy = 'no-referrer';
    image.addEventListener('error', () => root.remove(), {once: true});
    image.src = url;
    root.append(image);
    return root;
  };
  const addVisuals = (section, question, offline) => {
    const alt = typeof question.imageAlt === 'string' ? question.imageAlt.trim() : '';
    const diagram = renderMermaid(question.mermaidContent, alt);
    const svg = renderSvg(question.svgContent, alt);
    const image = renderImage(question.imageUrl, alt, offline);
    if (diagram) section.append(diagram);
    if (svg) section.append(svg);
    if (image) section.append(image);
  };

  const status = document.querySelector('#status');
  const form = document.querySelector('#ask');
  const bootstrap = document.querySelector('#ask-user-bootstrap');
  const offline = bootstrap !== null;
  const download = (blob, name) => {
    const link = element('a');
    link.download = name;
    link.href = URL.createObjectURL(blob);
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 30000);
  };
  const main = async () => {
    let token;
    const request = async (path, method = 'GET', body, extra = {}) => {
      if (offline) throw Error('Offline copies cannot access a session.');
      const headers = {'Content-Type': 'application/json', ...extra};
      if (token) headers.Authorization = 'Bearer ' + token;
      const response = await fetch(path, {method, headers, body});
      if (!response.ok) throw Error((await response.json()).error || 'Request failed');
      return response;
    };
    const api = async (path, method, value) =>
      (await request(path, method, JSON.stringify(value))).json();
    let ask;
    if (offline) {
      ask = JSON.parse(bootstrap.textContent);
    } else {
      const pair = new URLSearchParams(location.hash.slice(1)).get('pair');
      if (!pair) throw Error('This link is missing its pairing code.');
      token = (await api('/api/session', 'POST', {pairingCode: pair})).token;
      history.replaceState(null, '', location.pathname);
      ask = await api('/api/ask');
    }
    const readers = [];
    for (const group of ask.contract.questionGroups) {
      form.append(element('h2', group.title));
      for (const question of group.questions) {
        const section = element('section');
        const heading = element('h3');
        appendInlineMarkdown(heading, question.prompt);
        section.append(heading);
        for (const field of ['context', 'intent', 'helpText']) {
          const rendered = renderMarkdown(question[field], 'rich-text rich-' + field);
          if (rendered) section.append(rendered);
        }
        addVisuals(section, question, offline);
        const draft = ask.draftAnswers?.[question.id] ?? {};
        const initial = draft.value ?? question.defaultValue;
        const skip = element('input');
        skip.type = 'checkbox';
        skip.checked = !question.required && Boolean(draft.skipped);
        const skipLabel = element('label', 'Skip this optional question');
        skipLabel.prepend(skip);
        skipLabel.hidden = question.required;
        section.append(skipLabel);
        const other = element('textarea');
        other.value = draft.freeText ?? '';
        other.placeholder = 'Explanation or alternative answer';
        const c = question.constraints ?? {};
        let read;
        if (question.type === 'text') {
          const input = element('textarea');
          input.value = initial ?? '';
          if (c.minLength != null) input.minLength = c.minLength;
          if (c.maxLength != null) input.maxLength = c.maxLength;
          section.append(input);
          read = () => ({value: input.value});
        } else if (question.type === 'number') {
          const input = element('input');
          input.type = 'number';
          input.step = 'any';
          input.value = initial ?? '';
          if (c.minimum != null) input.min = c.minimum;
          if (c.maximum != null) input.max = c.maximum;
          section.append(input);
          read = () => input.value === '' ? {} : {value: input.valueAsNumber};
        } else if (question.type === 'boolean' || question.type === 'singleChoice') {
          const select = element('select');
          select.append(new Option('Choose…', ''));
          const boolean = question.type === 'boolean';
          const options = boolean ? [{label: 'Yes', value: 'true'}, {label: 'No', value: 'false'}] : question.options;
          for (const option of options ?? []) select.append(new Option(option.label, option.value));
          select.value = initial == null ? '' : String(initial);
          if (!boolean) other.placeholder = 'Other';
          section.append(select);
          read = () => select.value === '' ? {} : {value: boolean ? select.value === 'true' : select.value};
        } else if (question.type === 'multipleChoice') {
          const inputs = [];
          for (const option of question.options ?? []) {
            const checkbox = element('input');
            checkbox.type = 'checkbox';
            checkbox.checked = initial?.includes(option.value) ?? false;
            checkbox.value = option.value;
            const label = element('label', option.label);
            label.prepend(checkbox);
            section.append(label);
            inputs.push(checkbox);
          }
          other.placeholder = 'Other';
          read = () => ({value: inputs.filter(item => item.checked).map(item => item.value)});
        } else if (question.type === 'file' || question.type === 'audio') {
          const select = element('select');
          select.append(new Option('No stored attachment', ''));
          for (const file of ask.attachments ?? []) {
            if (file.questionId === question.id) select.append(new Option(file.fileName, file.attachmentId));
          }
          select.value = draft.attachmentIds?.[0] ?? '';
          section.append(select);
          const input = element('input');
          input.type = 'file';
          input.accept = (c.allowedMediaTypes ?? []).join(',') || (question.type === 'audio' ? 'audio/*' : '');
          if (!offline) section.append(input);
          read = async () => {
            const file = input.files[0];
            if (file && !offline) {
              const response = await request('/api/attachments/' + encodeURIComponent(question.id), 'POST', file, {
                'X-Ask-Generation': String(ask.generation), 'X-File-Name': encodeURIComponent(file.name),
                'Content-Type': file.type || 'application/octet-stream'
              });
              const saved = await response.json();
              select.append(new Option(saved.fileName, saved.attachmentId));
              select.value = saved.attachmentId;
              input.value = '';
            }
            return {attachmentIds: select.value ? [select.value] : []};
          };
        } else {
          throw Error('Unsupported input type.');
        }
        if (question.type !== 'text') section.append(other);
        readers.push(async draftOnly => {
          const value = skip.checked ? {skipped: true} : await read();
          if (!skip.checked && other.value.trim()) value.freeText = other.value.trim();
          if (draftOnly && !value.skipped && !value.freeText && !value.attachmentIds?.length &&
              (value.value == null || value.value === '' || value.value.length === 0)) return null;
          AskUserAnswerValidator.validate(question, value);
          return [question.id, value];
        });
        form.append(section);
      }
    }
    const submit = element('button', offline ? 'Download answers' : 'Submit answers');
    submit.type = 'submit';
    form.append(submit);
    const save = document.querySelector('#save-copy');
    if (save) save.hidden = false;
    form.noValidate = true;
    form.hidden = false;
    status.textContent = offline ? 'Download this file’s answers for the original workflow.' : 'Answers are sent only to this local session.';
    const collect = async draftOnly => {
      try {
        submit.disabled = true;
        if (save) save.disabled = true;
        const entries = [];
        for (const read of readers) {
          const pair = await read(draftOnly);
          if (pair) entries.push(pair);
        }
        const submittedAnswers = Object.fromEntries(entries);
        const request = {expectedGeneration: ask.generation, answers: submittedAnswers};
        if (draftOnly) {
          const next = await api('/api/draft', 'PUT', request);
          ask.generation = next.generation;
          const page = await apiDocument();
          download(page, 'ask-' + ask.askId + '.html');
          status.textContent = 'Draft saved. Keep the offline copy private.';
          return;
        }
        request.operationId = crypto.randomUUID();
        if (offline) {
          const submission = {schemaVersion: 1, askId: ask.askId, ...request};
          download(new Blob([JSON.stringify(submission)], {type: 'application/json'}), 'answers-' + ask.askId + '.json');
        } else {
          const receipt = await api('/api/submit', 'POST', request);
          status.textContent = 'Submitted. Receipt generation ' + receipt.generation + '.';
          form.hidden = true;
          save.hidden = true;
        }
      } catch (error) {
        status.textContent = error.message;
      } finally {
        submit.disabled = false;
        if (save) save.disabled = false;
      }
    };
    const apiDocument = async () => (await request('/api/offline')).blob();
    if (save) save.onclick = () => collect(true);
    form.onsubmit = event => { event.preventDefault(); collect(false); };
  };
  main().catch(error => { status.textContent = error.message; });
})();
