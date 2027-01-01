-- A discounted contact now weighs as much as an undiscounted view.
ALTER TABLE familiarity ADD COLUMN contact INTEGER NOT NULL DEFAULT 0;
-- Only the most recent window can be separated from the accumulated score.
-- In v1 contacts weighed 4 or 2 and views weighed 1 or 0.5.
UPDATE familiarity SET score=score-weight/2, weight=weight/2, contact=1
WHERE weight IN (2,4);
PRAGMA user_version=2;
