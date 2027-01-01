-- Eight more numbers for each hour. All may be empty, so older versions of Headroom go on as before.
alter table public.hours
    add column chip            text     check (chip in ('intel', 'amd', 'arm', 'other')),
    add column drive_gb        integer  check (drive_gb between 1 and 100000),
    add column drive_free      smallint check (drive_free between 0 and 100),
    add column battery_health  smallint check (battery_health between 0 and 120),
    add column uptime_hours    integer  check (uptime_hours between 0 and 100000),
    add column graphics_middle smallint check (graphics_middle between 0 and 100),
    add column heat_most       smallint check (heat_most between 0 and 130),
    -- The lowest speed of the processor, in percent of its normal speed. Below 100 something held it back or it had little to do.
    add column clock_low       smallint check (clock_low between 0 and 1000);
grant insert (chip, drive_gb, drive_free, battery_health, uptime_hours, graphics_middle, heat_most, clock_low) on public.hours to anon;
