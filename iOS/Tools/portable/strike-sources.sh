# Single source list for the native audit, Linux audit and portable test target.
strike_sources=(
  iOS/Core/{Ball,Calibration,LeadOptics,Launch,Spin,HorizontalDelivery,SharedImpact,IronCalibration,IronFlight,FoamFlight}.swift
  iOS/App/Strike{Capture,Tracker,Launch,Club,Rotation,Analysis,Network,ClubML,BallML,DeliveryML,Approach}.swift
  iOS/App/TrailImpact.swift iOS/Tools/portable/LeadTriggerAudit.swift iOS/Tools/StrikeAudit.swift
)
