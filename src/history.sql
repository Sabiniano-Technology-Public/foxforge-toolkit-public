BEGIN TRANSACTION;
CREATE TABLE observations (
 site VARCHAR NOT NULL, epoch BIGINT NOT NULL, source VARCHAR NOT NULL,
 decision VARCHAR NOT NULL, samples INTEGER NOT NULL, incomplete INTEGER NOT NULL,
 violations INTEGER NOT NULL, peak_delay_ms DOUBLE, peak_jitter_ms DOUBLE, peak_loss_percent DOUBLE,
 inbound VARCHAR NOT NULL, outbound VARCHAR NOT NULL,
 PRIMARY KEY(site,epoch,source)
);
CREATE INDEX review_status ON observations(decision,epoch);
CREATE VIEW review_queue AS
 SELECT site,epoch,source,decision,violations,incomplete,inbound,outbound FROM observations
 WHERE decision IN ('blocked','hold');

-- Rank known peaks first. Use integer comparisons so the nearest-rank
-- percentile has the same result with either integer or floating division.
CREATE VIEW voice_trend AS
 WITH ranked AS (
  SELECT *,
   ROW_NUMBER() OVER (PARTITION BY site,source ORDER BY peak_jitter_ms IS NULL,peak_jitter_ms) AS rj,
   ROW_NUMBER() OVER (PARTITION BY site,source ORDER BY peak_delay_ms IS NULL,peak_delay_ms) AS rd,
   ROW_NUMBER() OVER (PARTITION BY site,source ORDER BY peak_loss_percent IS NULL,peak_loss_percent) AS rl,
   COUNT(peak_jitter_ms) OVER (PARTITION BY site,source) AS nj,
   COUNT(peak_delay_ms) OVER (PARTITION BY site,source) AS nd,
   COUNT(peak_loss_percent) OVER (PARTITION BY site,source) AS nl
  FROM observations
 )
 SELECT site,source,COUNT(*) AS windows,MIN(epoch) AS first_epoch,MAX(epoch) AS last_epoch,
 SUM(CASE WHEN decision='blocked' THEN 1 ELSE 0 END) AS blocked,
 SUM(CASE WHEN decision='hold' THEN 1 ELSE 0 END) AS held,
 MIN(CASE WHEN rj*100 >= nj*95 THEN peak_jitter_ms END) AS p95_peak_jitter_ms,MAX(nj) AS observed_windows,
 MIN(CASE WHEN rd*100 >= nd*95 THEN peak_delay_ms END) AS p95_peak_delay_ms,MAX(nd) AS delay_windows,
 MIN(CASE WHEN rl*100 >= nl*95 THEN peak_loss_percent END) AS p95_peak_loss_percent,MAX(nl) AS loss_windows,
 MAX(peak_delay_ms) AS worst_delay_ms,MAX(peak_jitter_ms) AS worst_jitter_ms,
 MAX(peak_loss_percent) AS worst_loss_percent,SUM(incomplete) AS incomplete_samples
 FROM ranked GROUP BY site,source;
