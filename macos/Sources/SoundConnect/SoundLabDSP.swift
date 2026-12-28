// Sound Lab's signal chain, run on the Mac before audio reaches the headset.
// It goes well past what the headset's own five-band equalizer allows:
//
//   preamp -> sub-bass guard (steep high-pass) -> bass shelf (down to off)
//   -> 10-band parametric EQ -> pitch shift -> stereo width and balance
//   -> loudness maximizer (drive + limiter) -> output gain
//
// Everything here is plain math with no allocation while running, so it is
// safe to call from Core Audio's real-time thread.

import Foundation

/// Everything the user can set in Sound Lab. Saved as JSON.
struct SoundLabSettings: Codable, Equatable {
    var enabled = false
    /// dB, before anything else.
    var preamp: Float = 0
    /// Steep high-pass that removes the deepest bass, in Hz. 0 is off.
    var subGuardHz: Float = 0
    /// Low shelf at `bassHz`, in dB. At `SoundLabSettings.bassOff` or below, bass is cut completely.
    var bass: Float = 0
    var bassHz: Float = 150
    /// Gains in dB for `SoundLabSettings.bandFrequencies`.
    var bands: [Float] = Array(repeating: 0, count: 10)
    /// How narrow each band is.
    var bandQ: Float = 1.2
    /// Semitones, fractions allowed.
    var pitch: Float = 0
    /// 0 mono, 1 normal, 2 extra wide.
    var width: Float = 1
    /// -1 all left, +1 all right.
    var balance: Float = 0
    /// dB of gain pushed into the limiter.
    var drive: Float = 0
    /// Highest level the limiter lets out, in dBFS.
    var ceiling: Float = -1
    var limiter = true
    /// dB, last.
    var output: Float = 0
    /// Hearing-test compensation in dB per band, each ear on its own.
    var hearingLeft: [Float] = Array(repeating: 0, count: 10)
    var hearingRight: [Float] = Array(repeating: 0, count: 10)
    /// 0 off to 1 strong: blends a little of each side into the other, like speakers.
    var crossfeed: Float = 0
    /// Evens out loud and quiet songs and videos.
    var leveler = false
    /// How hard the leveler works, 0 to 1.
    var levelerAmount: Float = 0.6

    static let bandFrequencies: [Float] = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000]
    static let bassOff: Float = -40

    init() {}

    /// Reads settings saved by any version: missing fields keep their defaults,
    /// so adding features never wipes someone's sound.
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let d = SoundLabSettings()
        func v<T: Decodable>(_ key: CodingKeys, _ fallback: T) -> T { (try? c.decodeIfPresent(T.self, forKey: key)) ?? fallback }
        enabled = v(.enabled, d.enabled)
        preamp = v(.preamp, d.preamp)
        subGuardHz = v(.subGuardHz, d.subGuardHz)
        bass = v(.bass, d.bass)
        bassHz = v(.bassHz, d.bassHz)
        bands = v(.bands, d.bands)
        bandQ = v(.bandQ, d.bandQ)
        pitch = v(.pitch, d.pitch)
        width = v(.width, d.width)
        balance = v(.balance, d.balance)
        drive = v(.drive, d.drive)
        ceiling = v(.ceiling, d.ceiling)
        limiter = v(.limiter, d.limiter)
        output = v(.output, d.output)
        hearingLeft = v(.hearingLeft, d.hearingLeft)
        hearingRight = v(.hearingRight, d.hearingRight)
        crossfeed = v(.crossfeed, d.crossfeed)
        leveler = v(.leveler, d.leveler)
        levelerAmount = v(.levelerAmount, d.levelerAmount)
    }
}

/// Ready-made starting points. "XM5 Reference" tames the WH-1000XM5's
/// stock bass and low-mid lift and adds back some treble air.
enum SoundLabPreset: String, CaseIterable, Identifiable {
    case flat = "Flat"
    case xm5Reference = "XM5 Reference"
    case bassOff = "Bass Off"
    case noRumble = "No Rumble (ANC friendly)"
    case bassBoost = "Bass Boost"
    case vocal = "Vocal / Podcast"
    case maxLoud = "Maximum Loudness"
    case chipmunk = "Pitch Up"
    case deep = "Pitch Down"

    var id: String { rawValue }

    func apply(to base: SoundLabSettings) -> SoundLabSettings {
        var s = SoundLabSettings()
        s.enabled = base.enabled
        // A preset changes the sound, never the listener's hearing match.
        s.hearingLeft = base.hearingLeft
        s.hearingRight = base.hearingRight
        switch self {
        case .flat: break
        case .xm5Reference:
            s.bands = [0, -1.5, -3, -2.5, -1, 0, 0.5, 2, 2.5, 3]
            s.subGuardHz = 20
        case .bassOff:
            s.bass = SoundLabSettings.bassOff
            s.bassHz = 250
            s.subGuardHz = 120
        case .noRumble:
            s.subGuardHz = 60
            s.bands = [0, -3, -1.5, 0, 0, 0, 0, 0, 0, 0]
        case .bassBoost:
            s.bass = 8
            s.bassHz = 120
            s.preamp = -6
            s.limiter = true
        case .vocal:
            s.subGuardHz = 90
            s.bands = [0, 0, -2, -1.5, 0, 1.5, 3, 2.5, 0.5, -1]
        case .maxLoud:
            s.drive = 12
            s.ceiling = -0.3
            s.limiter = true
            s.bands = [0, 1, 0.5, 0, 0, 0, 0.5, 1.5, 1.5, 1]
        case .chipmunk:
            s.pitch = 5
        case .deep:
            s.pitch = -4
        }
        return s
    }
}

/// One second-order IIR filter section (RBJ cookbook), transposed direct form II.
struct Biquad {
    var b0: Float = 1, b1: Float = 0, b2: Float = 0, a1: Float = 0, a2: Float = 0
    var z1L: Float = 0, z2L: Float = 0, z1R: Float = 0, z2R: Float = 0

    static let identity = Biquad()

    @inline(__always)
    mutating func process(_ l: inout Float, _ r: inout Float) {
        let yl = b0 * l + z1L
        z1L = b1 * l - a1 * yl + z2L
        z2L = b2 * l - a2 * yl
        l = yl
        let yr = b0 * r + z1R
        z1R = b1 * r - a1 * yr + z2R
        z2R = b2 * r - a2 * yr
        r = yr
    }

    @inline(__always)
    mutating func processLeft(_ x: inout Float) {
        let y = b0 * x + z1L
        z1L = b1 * x - a1 * y + z2L
        z2L = b2 * x - a2 * y
        x = y
    }

    @inline(__always)
    mutating func processRight(_ x: inout Float) {
        let y = b0 * x + z1R
        z1R = b1 * x - a1 * y + z2R
        z2R = b2 * x - a2 * y
        x = y
    }

    /// Gain in dB at frequency `f`.
    func magnitudeDB(at f: Float, rate: Float) -> Float {
        let w = 2 * Float.pi * f / rate
        let c1 = cosf(w), s1 = sinf(w), c2 = cosf(2 * w), s2 = sinf(2 * w)
        let nr = b0 + b1 * c1 + b2 * c2, ni = -(b1 * s1 + b2 * s2)
        let dr = 1 + a1 * c1 + a2 * c2, di = -(a1 * s1 + a2 * s2)
        let mag = sqrtf((nr * nr + ni * ni) / max(dr * dr + di * di, 1e-12))
        return 20 * log10f(max(mag, 1e-9))
    }

    /// Keeps the running state, so a coefficient change doesn't click.
    mutating func setCoefficients(from other: Biquad) {
        b0 = other.b0; b1 = other.b1; b2 = other.b2; a1 = other.a1; a2 = other.a2
    }

    private static func normalized(_ b0: Float, _ b1: Float, _ b2: Float, _ a0: Float, _ a1: Float, _ a2: Float) -> Biquad {
        Biquad(b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0)
    }

    static func peaking(_ f: Float, q: Float, gainDB: Float, rate: Float) -> Biquad {
        if abs(gainDB) < 0.01 { return identity }
        let a = powf(10, gainDB / 40)
        let w = 2 * Float.pi * min(f, rate * 0.45) / rate
        let alpha = sinf(w) / (2 * q)
        let c = cosf(w)
        return normalized(1 + alpha * a, -2 * c, 1 - alpha * a, 1 + alpha / a, -2 * c, 1 - alpha / a)
    }

    static func lowShelf(_ f: Float, gainDB: Float, rate: Float) -> Biquad {
        if abs(gainDB) < 0.01 { return identity }
        let a = powf(10, gainDB / 40)
        let w = 2 * Float.pi * min(f, rate * 0.45) / rate
        let c = cosf(w)
        let alpha = sinf(w) / 2 * sqrtf(2) // shelf slope 1
        let sa = 2 * sqrtf(a) * alpha
        return normalized(
            a * ((a + 1) - (a - 1) * c + sa), 2 * a * ((a - 1) - (a + 1) * c), a * ((a + 1) - (a - 1) * c - sa),
            (a + 1) + (a - 1) * c + sa, -2 * ((a - 1) + (a + 1) * c), (a + 1) + (a - 1) * c - sa)
    }

    static func highPass(_ f: Float, q: Float, rate: Float) -> Biquad {
        let w = 2 * Float.pi * min(f, rate * 0.45) / rate
        let alpha = sinf(w) / (2 * q)
        let c = cosf(w)
        return normalized((1 + c) / 2, -(1 + c), (1 + c) / 2, 1 + alpha, -2 * c, 1 - alpha)
    }
}

/// Real-time pitch shifter: two read heads sweep a short delay line at a
/// different speed than it is written, crossfaded with sine windows so the
/// jumps aren't heard. Tempo stays the same.
struct PitchShifter {
    static let size = 16384
    static let mask = size - 1
    private var bufL: UnsafeMutablePointer<Float>
    private var bufR: UnsafeMutablePointer<Float>
    private var write = 0
    private var phase: Float = 0
    var window: Float = 2048

    init() {
        bufL = .allocate(capacity: Self.size)
        bufR = .allocate(capacity: Self.size)
        bufL.initialize(repeating: 0, count: Self.size)
        bufR.initialize(repeating: 0, count: Self.size)
    }

    func free() {
        bufL.deallocate()
        bufR.deallocate()
    }

    @inline(__always)
    private func read(_ buf: UnsafeMutablePointer<Float>, delay: Float) -> Float {
        let pos = Float(write) - delay
        let i = Int(floorf(pos))
        let frac = pos - Float(i)
        let a = buf[i & Self.mask]
        let b = buf[(i + 1) & Self.mask]
        return a + (b - a) * frac
    }

    @inline(__always)
    mutating func process(_ l: inout Float, _ r: inout Float, ratio: Float) {
        bufL[write] = l
        bufR[write] = r
        // The delay shrinks (pitch up) or grows (pitch down) by (ratio - 1) per sample.
        phase -= (ratio - 1) / window
        phase -= floorf(phase)
        let p2 = phase + 0.5 - floorf(phase + 0.5)
        let d1 = phase * window + 1
        let d2 = p2 * window + 1
        let g1 = sinf(Float.pi * phase)
        let g2 = sinf(Float.pi * p2)
        l = read(bufL, delay: d1) * g1 + read(bufL, delay: d2) * g2
        r = read(bufR, delay: d1) * g1 + read(bufR, delay: d2) * g2
        write = (write + 1) & Self.mask
    }
}

/// The whole chain. Create once per sample rate; call `update` from the
/// audio thread when the settings change, then `process` for each buffer.
final class SoundLabChain {
    private(set) var rate: Float
    private var settings = SoundLabSettings()
    // 4 high-pass sections (48 dB/octave), 1 shelf, 10 bands.
    private var guardStages = [Biquad](repeating: .identity, count: 4)
    private var shelf = Biquad.identity
    private var eq = [Biquad](repeating: .identity, count: 10)
    private var hearL = [Biquad](repeating: .identity, count: 10)
    private var hearR = [Biquad](repeating: .identity, count: 10)
    private var hasHearing = false
    // Crossfeed: low-passed, slightly delayed copy of the other side.
    private var cfLowL: Float = 0, cfLowR: Float = 0, cfCoef: Float = 0, cfGain: Float = 0, cfDry: Float = 1
    private var cfBufL = [Float](repeating: 0, count: 64), cfBufR = [Float](repeating: 0, count: 64)
    private var cfPos = 0, cfDelay = 13
    // Leveler: slow automatic gain toward a target loudness.
    private var lvPower: Float = 0, lvGain: Float = 1, lvPowerCoef: Float = 0.9999, lvUp: Float = 0.9999, lvDown: Float = 0.999
    private var lvTarget: Float = 0.12, lvMaxGain: Float = 4, lvMinGain: Float = 0.5
    /// While true (the hold-to-compare shortcut), audio passes through untouched.
    var bypass = false
    private var pitch = PitchShifter()
    private var pitchRatio: Float = 1
    private var envelope: Float = 1
    private var preGain: Float = 1, driveGain: Float = 1, ceilingLin: Float = 0.89, outGain: Float = 1
    private var gainL: Float = 1, gainR: Float = 1
    private var releaseCoef: Float = 0.999, attackCoef: Float = 0.5
    /// Level meters for the UI, peak since last read.
    private(set) var meterIn: Float = 0
    private(set) var meterOut: Float = 0
    private(set) var meterReduction: Float = 0

    init(rate: Float) {
        self.rate = rate
        pitch.window = (rate * 0.045).rounded()
        update(settings)
    }

    deinit { pitch.free() }

    func update(_ s: SoundLabSettings) {
        settings = s
        let guardQs: [Float] = [0.5098, 0.6013, 0.9000, 2.5629] // 8th-order Butterworth
        for i in 0..<4 {
            guardStages[i].setCoefficients(
                from: s.subGuardHz > 0 ? .highPass(s.subGuardHz, q: guardQs[i], rate: rate) : .identity)
        }
        // At "off", a steep shelf plus a high-pass at the same corner removes the bass.
        shelf.setCoefficients(from: .lowShelf(s.bassHz, gainDB: max(s.bass, SoundLabSettings.bassOff), rate: rate))
        for i in 0..<10 {
            let gain = i < s.bands.count ? s.bands[i] : 0
            eq[i].setCoefficients(
                from: .peaking(SoundLabSettings.bandFrequencies[i], q: s.bandQ, gainDB: gain, rate: rate))
        }
        hasHearing = false
        for i in 0..<10 {
            let l = i < s.hearingLeft.count ? s.hearingLeft[i] : 0
            let r = i < s.hearingRight.count ? s.hearingRight[i] : 0
            if abs(l) > 0.01 || abs(r) > 0.01 { hasHearing = true }
            let f = SoundLabSettings.bandFrequencies[i]
            hearL[i].setCoefficients(from: .peaking(f, q: 1.0, gainDB: l, rate: rate))
            hearR[i].setCoefficients(from: .peaking(f, q: 1.0, gainDB: r, rate: rate))
        }
        let amount = max(0, min(1, s.crossfeed))
        cfGain = amount * 0.35
        cfDry = 1 / (1 + cfGain)  // keeps the level steady as the blend rises
        cfCoef = expf(-2 * Float.pi * 700 / rate)
        cfDelay = max(1, min(60, Int((0.0003 * rate).rounded())))
        let strength = max(0, min(1, s.levelerAmount))
        lvTarget = powf(10, -18 / 20)  // about -18 dBFS RMS
        lvMaxGain = powf(10, (4 + 8 * strength) / 20)
        lvMinGain = powf(10, -(3 + 6 * strength) / 20)
        lvPowerCoef = expf(-1 / (0.4 * rate))
        lvUp = expf(-1 / ((3.0 - 1.5 * strength) * rate))
        lvDown = expf(-1 / (0.35 * rate))
        pitchRatio = powf(2, s.pitch / 12)
        preGain = db(s.preamp)
        driveGain = db(s.drive)
        ceilingLin = db(min(s.ceiling, 0))
        outGain = db(s.output)
        let b = max(-1, min(1, s.balance))
        gainL = b > 0 ? 1 - b : 1
        gainR = b < 0 ? 1 + b : 1
        attackCoef = expf(-1 / (0.0008 * rate))
        releaseCoef = expf(-1 / (0.12 * rate))
    }

    /// Peak levels since the last read, then reset.
    func readMeters() -> (input: Float, output: Float, reduction: Float) {
        defer { meterIn = 0; meterOut = 0; meterReduction = 0 }
        return (meterIn, meterOut, meterReduction)
    }

    @inline(__always) private func db(_ v: Float) -> Float { powf(10, v / 20) }

    /// Processes one stereo frame in place.
    @inline(__always)
    func process(_ l: inout Float, _ r: inout Float) {
        meterIn = max(meterIn, abs(l), abs(r))
        if bypass {
            meterOut = max(meterOut, abs(l), abs(r))
            return
        }
        l *= preGain
        r *= preGain
        if settings.subGuardHz > 0 {
            for i in 0..<4 { guardStages[i].process(&l, &r) }
        }
        shelf.process(&l, &r)
        for i in 0..<10 { eq[i].process(&l, &r) }
        if hasHearing {
            for i in 0..<10 {
                hearL[i].processLeft(&l)
                hearR[i].processRight(&r)
            }
        }
        if abs(pitchRatio - 1) > 0.0005 {
            pitch.process(&l, &r, ratio: pitchRatio)
        }
        if settings.width != 1 {
            let mid = (l + r) * 0.5
            let side = (l - r) * 0.5 * settings.width
            l = mid + side
            r = mid - side
        }
        if cfGain > 0 {
            cfBufL[cfPos] = l
            cfBufR[cfPos] = r
            let read = (cfPos - cfDelay + 64) & 63
            cfLowL = cfBufL[read] + (cfLowL - cfBufL[read]) * cfCoef
            cfLowR = cfBufR[read] + (cfLowR - cfBufR[read]) * cfCoef
            let nl = (l + cfLowR * cfGain) * cfDry
            let nr = (r + cfLowL * cfGain) * cfDry
            l = nl
            r = nr
            cfPos = (cfPos + 1) & 63
        }
        l *= gainL
        r *= gainR
        if settings.leveler {
            let power = (l * l + r * r) * 0.5
            lvPower = power + (lvPower - power) * lvPowerCoef
            let rms = sqrtf(lvPower)
            // Below about -50 dBFS it's silence or a fade: hold the gain.
            if rms > 0.003 {
                let want = max(lvMinGain, min(lvMaxGain, lvTarget / rms))
                lvGain = want + (lvGain - want) * (want > lvGain ? lvUp : lvDown)
            }
            l *= lvGain
            r *= lvGain
        }
        l *= driveGain
        r *= driveGain
        if settings.limiter {
            // Stereo-linked peak limiter: fast attack, smooth release.
            let peak = max(abs(l), abs(r))
            let target: Float = peak > ceilingLin ? ceilingLin / peak : 1
            let coef = target < envelope ? attackCoef : releaseCoef
            envelope = target + (envelope - target) * coef
            l *= envelope
            r *= envelope
            meterReduction = max(meterReduction, 1 - envelope)
            // Anything the envelope was too slow for gets a soft clip at the ceiling.
            l = softClip(l, ceilingLin)
            r = softClip(r, ceilingLin)
        }
        l *= outGain
        r *= outGain
        // Never send anything above full scale to the headset.
        l = max(-1, min(1, l))
        r = max(-1, min(1, r))
        meterOut = max(meterOut, abs(l), abs(r))
    }

    @inline(__always)
    private func softClip(_ x: Float, _ ceiling: Float) -> Float {
        let knee = ceiling * 0.9
        let ax = abs(x)
        if ax <= knee { return x }
        let over = (ax - knee) / (ceiling - knee)
        let shaped = knee + (ceiling - knee) * tanhf(over)
        return x < 0 ? -shaped : shaped
    }
}
