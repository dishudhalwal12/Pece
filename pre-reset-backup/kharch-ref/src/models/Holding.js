import mongoose from 'mongoose';

const HoldingSchema = new mongoose.Schema(
  {
    userId: {
      type: mongoose.Schema.Types.ObjectId,
      ref: 'User',
      required: true,
      index: true,
    },
    assetType: {
      type: String,
      enum: ['MUTUAL_FUND', 'STOCK', 'FIXED'],
      default: 'MUTUAL_FUND',
    },
    symbolOrSchemeCode: {
      type: String,
      required: true,
      trim: true,
    },
    name: {
      type: String,
      required: true,
      trim: true,
    },
    units: {
      type: Number,
      default: 0,
    },
    avgBuyPrice: {
      type: Number,
      default: 0,
    },
    totalInvested: {
      type: Number,
      default: 0,
    },
    lastNav: {
      type: Number,
      default: 0,
    },
    lastNavUpdatedAt: {
      type: Date,
    },
    linkedSipKeywords: {
      type: [String],
      default: [],
    },
  },
  { timestamps: true }
);

HoldingSchema.index({ userId: 1, symbolOrSchemeCode: 1 }, { unique: true });

export default mongoose.models.Holding || mongoose.model('Holding', HoldingSchema);
