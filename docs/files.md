# Files

Drop files anywhere on the overlay, click 📎, or run `omarchly attach report.pdf sales.xlsx`. They show as chips under the model row and stay attached across questions and mode changes until you remove them (✕, `omarchly detach`) or start a new session. Attach as many as you like while a session runs.

- **CSV and Excel** are read in full, every sheet. When a table is too big to send whole, Omarchly sends column statistics computed over every row plus the first and last rows, and says so.
- **With Claude, data files are also uploaded for code execution** (chip shows 🧮): Claude loads the whole file with Python and computes exact answers (sums, filters, trends) instead of estimating. This uses Claude's code execution tool: 1,550 free hours a month per organisation, then $0.05 an hour. Turn it off with `[files] code_execution = false`.
- **PDF:** Claude reads the PDF itself, including tables and charts. Other models get its text (`pdftotext`, from `poppler`).
- **Word (.docx)**, **JSON, SQL, Python and other code or text** are sent as text. **Images** go to models that can see them.
- Ask about the files with Ask, or press Assist with nothing else going on for a brief on what they contain. Files go with Assist, Say and every question.
- **Too long to send whole?** Omarchly searches the file on this computer and sends the parts that fit your question, each marked with its page, line or row, and tells the model that there's more. Claude reads PDFs of up to 100 pages itself; longer ones are searched the same way.
- Limits: 50 MB per file, images under 5 MB. Text sent per request is capped by `[files] max_inline_chars` (300,000 characters; 24,000 for local models, whose memory is smaller).

---

[← Back to the README](../README.md)
