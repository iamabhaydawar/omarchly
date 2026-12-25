# Experimental features

Turn these on in Settings > Experimental, or in config.toml under `[experimental]`. Turning one off puts everything back as it was.

## Interview practice (`interview_practice`)

Mock interviews to prepare with. It adds **Interview practice** to the dashboard's sidebar (`omarchly dashboard practice`).

1. Pick one of six interviews: Looking for Work, Behavioral, Coding, System Design, Case, or Recruiter Screen. Each has its own interviewer instructions, scoring criteria and answer structure. You can rewrite the interviewer's instructions per template, and put the original back.
2. Add the role, the company, the job description and your résumé. Paste them, or load a PDF, Word or text file.
3. Choose the number of questions (1 to 20), the length and tone of answers and feedback, and a style. **Coach** gives feedback after each answer and shows a suggested answer when you ask. **Mock interview** only asks questions, and keeps the feedback, scores and suggested answers for the end.
4. Answer by typing (Ctrl+Enter submits) or with **Speak**, then get a report with a score per criterion, strengths, what to work on and exercises.

Suggested answers use the shape the interview calls for: Situation, Task, Action, Result for behavioral questions; approach, code, time and space complexity and edge cases for coding; requirements, estimates, components and trade-offs for system design. They leave a gap like `[your result]` where your résumé doesn't say, instead of making something up.

Interviews are saved in `~/.local/share/omarchly/practice/` and listed with their scores and your progress per interview type. You can continue one you didn't finish.

It's for rehearsing, not for live interviews: Omarchly writes every question itself, only your microphone is recorded, and it can't run during a live session.

## Privacy controls (`privacy_controls`)

Adds to Settings > Privacy & data: what meeting reminders show (automatic, always the meeting, never the meeting, or no reminders), and an application log with its own retention. See [PRIVACY.md](../PRIVACY.md).

---

[← Back to the README](../README.md)
