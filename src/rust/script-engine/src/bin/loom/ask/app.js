(() => {
  'use strict';
  const status = document.querySelector('#status');
  const form = document.querySelector('#ask');
  const bootstrap = document.querySelector('#ask-user-bootstrap');
  const offline = bootstrap !== null;
  const element = (tag, text) => {
    const node = document.createElement(tag);
    if (text !== undefined) node.textContent = text;
    return node;
  };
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
        section.append(element('h3', question.prompt), element('p', question.context), element('p', question.intent));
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
