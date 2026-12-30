// Matching browser feedback for the paired and offline forms. Rust validates
// the complete submission again before issuing any receipt.
globalThis.AskUserAnswerValidator = {
  validate(question, answer) {
    const reject = message => { throw Error(question.prompt + ' — ' + message); };
    if (answer.skipped) {
      if (question.required) reject('This answer is required.');
      return;
    }
    const c = question.constraints ?? {};
    const value = answer.value;
    const other = answer.freeText?.trim();
    const choices = (question.options ?? []).map(item => item.value);
    if (question.type === 'text') {
      if (typeof value !== 'string' || value.length < (c.minLength ?? 0) ||
          value.length > (c.maxLength ?? Infinity)) reject('Check the permitted text length.');
    } else if (question.type === 'number' || question.type === 'boolean') {
      if (value == null && other) return;
      if (question.type === 'boolean') {
        if (typeof value !== 'boolean') reject('Choose Yes or No, or explain your answer.');
      } else if (!Number.isFinite(value) || value < (c.minimum ?? -Infinity) ||
                 value > (c.maximum ?? Infinity)) reject('Enter a number within the allowed range.');
    } else if (question.type === 'singleChoice') {
      if (other ? value != null : !choices.includes(value)) reject('Choose one option or enter Other.');
    } else if (question.type === 'multipleChoice') {
      const selected = value ?? [];
      if (!Array.isArray(selected) || selected.some(item => !choices.includes(item)) ||
          new Set(selected).size !== selected.length || (other && selected.includes(other))) {
        reject('Choose distinct options.');
      }
      const count = selected.length + Number(Boolean(other));
      if (count < (c.minSelections ?? 0) || count > (c.maxSelections ?? Infinity)) {
        reject('Check the allowed number of selections, including Other.');
      }
    } else if (!answer.attachmentIds?.length && !other) {
      reject('Choose an attachment or enter an explanation.');
    }
  }
};
