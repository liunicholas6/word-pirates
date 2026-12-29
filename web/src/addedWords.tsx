import { useRef, useState } from "preact/hooks";
import type { AddedWords } from "./protocol";

/** The longest list that can be pasted. Matches src/added_words.rs. */
const MAX_TEXT = 20_000;
/** How long a word can be. Matches SHORTEST_WORD in src/dict.rs and LONGEST_WORD in src/added_words.rs. */
const WORD_LENGTH = { min: 3, max: 24 };
/** Saving waits until nobody has typed for this long. */
const TYPING_MS = 300;

const countWords = (n: number) => `${n} ${n === 1 ? "word" : "words"}`;

/** The words that the host adds for the next game. Everyone else can read them. */
export function AddedWordsSetting({ added, editable, save }: { added: AddedWords; editable: boolean; save(text: string): void }) {
  if (editable) return <WordBox added={added} save={save} />;
  if (!added.words.length) return null;
  return (
    <details class="addedwords">
      <summary>{countWords(added.words.length)} added to the dictionary</summary>
      <p class="list">{added.words.join(", ")}</p>
    </details>
  );
}

function WordBox({ added, save }: { added: AddedWords; save(text: string): void }) {
  // After this the text is the host's. Tidying it up while they type would get in their way.
  const [initial] = useState(() => added.words.join(", "));
  const [tooLong, setTooLong] = useState(false);
  const timer = useRef(0);

  const submit = (text: string) => {
    clearTimeout(timer.current);
    setTooLong(text.length > MAX_TEXT);
    if (text.length <= MAX_TEXT) save(text);
  };

  return (
    <div class="addedwords">
      <label>
        <span>Add your own words</span>
        <textarea
          rows={3}
          defaultValue={initial}
          placeholder="Paste a list of words"
          autocapitalize="off" autocomplete="off" spellcheck={false}
          onInput={(e) => {
            const { value } = e.currentTarget;
            clearTimeout(timer.current);
            timer.current = window.setTimeout(() => submit(value), TYPING_MS);
          }}
          onChange={(e) => submit(e.currentTarget.value)}
        />
      </label>
      <div role="status">
        {tooLong
          ? <p class="problem">That list is too long, so it wasn't saved. Keep it under {MAX_TEXT.toLocaleString()} characters.</p>
          : <Saved added={added} />}
      </div>
    </div>
  );
}

/** What became of the list. */
function Saved({ added }: { added: AddedWords }) {
  const shown = added.left_out.slice(0, 8);
  const more = added.left_out.length - shown.length;
  return (
    <>
      <p>
        {added.words.length
          ? `${countWords(added.words.length)} added. Everyone can play them in the next game, and bots know them too.`
          : "Everyone can play these in the next game, and bots know them too. Put spaces, commas or new lines between them."}
      </p>
      {shown.length > 0 && (
        <p>Left out: {shown.join(", ")}{more > 0 && ` and ${more} more`}. Words need {WORD_LENGTH.min} to {WORD_LENGTH.max} letters, all from A to Z.</p>
      )}
    </>
  );
}
